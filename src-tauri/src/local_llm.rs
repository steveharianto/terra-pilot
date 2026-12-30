use reqwest::Client;
use serde::Serialize;
use std::fs::{self, File};
use std::io::Write;
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter, Manager};

pub const LOCAL_LLM_PORT: u16 = 11435;
pub const LOCAL_LLM_BASE_URL: &str = "http://127.0.0.1:11435/v1";
pub const LOCAL_LLM_HEALTH_URL: &str = "http://127.0.0.1:11435/health";
pub const LOCAL_LLM_PROPS_URL: &str = "http://127.0.0.1:11435/props";
pub const LOCAL_MODEL_ID: &str = "qwen2.5-1.5b-instruct";
pub const LOCAL_MODEL_FILENAME: &str = "qwen2.5-1.5b-instruct-q4_k_m.gguf";
pub const LOCAL_MODEL_URL: &str =
    "https://huggingface.co/Qwen/Qwen2.5-1.5B-Instruct-GGUF/resolve/main/qwen2.5-1.5b-instruct-q4_k_m.gguf";
pub const LOCAL_MODEL_EXPECTED_BYTES: u64 = 1_117_320_736;
const MIN_VALID_MODEL_BYTES: u64 = 100 * 1024 * 1024;
const STATUS_EVENT: &str = "local-llm-status";

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LocalLlmStatus {
    pub state: String,
    pub downloaded_bytes: u64,
    pub total_bytes: u64,
    pub model_path: String,
    pub base_url: String,
    pub model_id: String,
    pub error: Option<String>,
}

struct ManagerInner {
    child: Option<Child>,
    status: LocalLlmStatus,
    download_in_progress: bool,
    start_in_progress: bool,
}

pub struct LocalLlmManager {
    inner: Arc<Mutex<ManagerInner>>,
    cancel_flag: Arc<AtomicBool>,
}

impl Default for LocalLlmManager {
    fn default() -> Self {
        Self::new()
    }
}

impl LocalLlmManager {
    pub fn new() -> Self {
        let model_path = model_path()
            .map(|p| p.display().to_string())
            .unwrap_or_default();
        Self {
            inner: Arc::new(Mutex::new(ManagerInner {
                child: None,
                status: LocalLlmStatus {
                    state: "not_downloaded".to_string(),
                    downloaded_bytes: 0,
                    total_bytes: LOCAL_MODEL_EXPECTED_BYTES,
                    model_path,
                    base_url: LOCAL_LLM_BASE_URL.to_string(),
                    model_id: LOCAL_MODEL_ID.to_string(),
                    error: None,
                },
                download_in_progress: false,
                start_in_progress: false,
            })),
            cancel_flag: Arc::new(AtomicBool::new(false)),
        }
    }

    pub fn get_status(&self, app: &AppHandle) -> LocalLlmStatus {
        let mut inner = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        if inner.download_in_progress || inner.start_in_progress {
            return inner.status.clone();
        }

        let mp = model_path().ok();
        if let Some(ref p) = mp {
            inner.status.model_path = p.display().to_string();
        }

        if find_llama_server(app).is_none() {
            inner.status.state = "missing_binary".to_string();
            inner.status.error = Some(
                "Bundled llama-server.exe not found. Reinstall Terra Pilot or run scripts/fetch-llama.ps1."
                    .to_string(),
            );
            return inner.status.clone();
        }

        // Check if our managed child process exited unexpectedly.
        let mut child_alive = false;
        if let Some(child) = inner.child.as_mut() {
            match child.try_wait() {
                Ok(None) => child_alive = true,
                _ => {
                    inner.child = None;
                    if inner.status.state == "ready" {
                        inner.status.state = "downloaded".to_string();
                    }
                }
            }
        }

        if child_alive && inner.status.state == "ready" {
            return inner.status.clone();
        }

        if inner.status.state == "error" {
            return inner.status.clone();
        }

        let file_size = mp
            .as_ref()
            .and_then(|p| fs::metadata(p).ok())
            .map(|m| m.len())
            .unwrap_or(0);

        if file_size >= MIN_VALID_MODEL_BYTES {
            inner.status.state = "downloaded".to_string();
            inner.status.downloaded_bytes = file_size;
            inner.status.total_bytes = file_size;
            inner.status.error = None;
        } else {
            let part_size = mp
                .as_ref()
                .map(|p| part_path(p))
                .and_then(|p| fs::metadata(p).ok())
                .map(|m| m.len())
                .unwrap_or(0);
            inner.status.state = "not_downloaded".to_string();
            inner.status.downloaded_bytes = part_size;
            inner.status.total_bytes = LOCAL_MODEL_EXPECTED_BYTES;
        }

        inner.status.clone()
    }

    pub fn cancel_download(&self) {
        self.cancel_flag.store(true, Ordering::SeqCst);
    }

    pub async fn ensure_ready(&self, app: AppHandle) -> Result<LocalLlmStatus, String> {
        let server_exe = find_llama_server(&app).ok_or_else(|| {
            let msg = "Bundled llama-server.exe not found. Reinstall Terra Pilot or run scripts/fetch-llama.ps1.".to_string();
            let mut inner = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            inner.status.state = "missing_binary".to_string();
            inner.status.error = Some(msg.clone());
            let snap = inner.status.clone();
            drop(inner);
            emit_status(&app, &snap);
            msg
        })?;

        let mp = model_path()?;
        let model_exists = fs::metadata(&mp)
            .map(|m| m.len() >= MIN_VALID_MODEL_BYTES)
            .unwrap_or(false);

        let (already_busy, current_status) = {
            let mut inner = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            if inner.download_in_progress || inner.start_in_progress {
                (true, inner.status.clone())
            } else if inner.status.state == "ready" {
                let alive = inner
                    .child
                    .as_mut()
                    .and_then(|c| c.try_wait().ok())
                    .map(|s| s.is_none())
                    .unwrap_or(false);
                if alive {
                    (true, inner.status.clone())
                } else {
                    inner.child = None;
                    (false, inner.status.clone())
                }
            } else {
                inner.status.model_path = mp.display().to_string();
                inner.status.error = None;
                if model_exists {
                    inner.start_in_progress = true;
                    inner.status.state = "starting".to_string();
                } else {
                    inner.download_in_progress = true;
                    inner.status.state = "downloading".to_string();
                    inner.status.downloaded_bytes = 0;
                    inner.status.total_bytes = LOCAL_MODEL_EXPECTED_BYTES;
                }
                (false, inner.status.clone())
            }
        };

        if already_busy {
            return Ok(current_status);
        }

        self.cancel_flag.store(false, Ordering::SeqCst);
        emit_status(&app, &current_status);

        let inner_arc = Arc::clone(&self.inner);
        let cancel_arc = Arc::clone(&self.cancel_flag);
        let app_clone = app.clone();

        tokio::spawn(async move {
            if !model_exists {
                match download_model_file(&app_clone, &inner_arc, &cancel_arc, &mp).await {
                    Ok(true) => {}
                    Ok(false) => {
                        // Cancelled by user
                        let snap = {
                            let mut inner = inner_arc.lock().unwrap_or_else(|e| e.into_inner());
                            inner.download_in_progress = false;
                            inner.start_in_progress = false;
                            inner.status.state = "not_downloaded".to_string();
                            inner.status.downloaded_bytes = 0;
                            inner.status.error = None;
                            inner.status.clone()
                        };
                        emit_status(&app_clone, &snap);
                        return;
                    }
                    Err(err) => {
                        let snap = {
                            let mut inner = inner_arc.lock().unwrap_or_else(|e| e.into_inner());
                            inner.download_in_progress = false;
                            inner.start_in_progress = false;
                            inner.status.state = "error".to_string();
                            inner.status.error = Some(err);
                            inner.status.clone()
                        };
                        emit_status(&app_clone, &snap);
                        return;
                    }
                }

                let snap = {
                    let mut inner = inner_arc.lock().unwrap_or_else(|e| e.into_inner());
                    inner.download_in_progress = false;
                    inner.start_in_progress = true;
                    inner.status.state = "starting".to_string();
                    inner.status.error = None;
                    inner.status.clone()
                };
                emit_status(&app_clone, &snap);
            }

            match start_server_inner(&inner_arc, &server_exe, &mp).await {
                Ok(()) => {
                    let snap = {
                        let mut inner = inner_arc.lock().unwrap_or_else(|e| e.into_inner());
                        inner.start_in_progress = false;
                        inner.download_in_progress = false;
                        inner.status.state = "ready".to_string();
                        inner.status.error = None;
                        inner.status.clone()
                    };
                    emit_status(&app_clone, &snap);
                    tokio::spawn(async {
                        crate::llm::prewarm_local_prompt().await;
                    });
                }
                Err(err) => {
                    let snap = {
                        let mut inner = inner_arc.lock().unwrap_or_else(|e| e.into_inner());
                        inner.start_in_progress = false;
                        inner.download_in_progress = false;
                        inner.status.state = "error".to_string();
                        inner.status.error = Some(err);
                        inner.status.clone()
                    };
                    emit_status(&app_clone, &snap);
                }
            }
        });

        Ok(current_status)
    }

    pub fn shutdown(&self) {
        let mut inner = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        kill_child(&mut inner.child);
    }
}

impl Drop for LocalLlmManager {
    fn drop(&mut self) {
        self.shutdown();
    }
}

fn kill_child(slot: &mut Option<Child>) {
    if let Some(mut child) = slot.take() {
        let _ = child.kill();
        let _ = child.wait();
    }
}

fn emit_status(app: &AppHandle, status: &LocalLlmStatus) {
    let _ = app.emit(STATUS_EVENT, status.clone());
}

pub fn models_dir() -> Result<PathBuf, String> {
    let local = dirs::data_local_dir()
        .ok_or_else(|| "Could not locate %LOCALAPPDATA% directory.".to_string())?;
    Ok(local.join("terra-pilot").join("models"))
}

pub fn model_path() -> Result<PathBuf, String> {
    Ok(models_dir()?.join(LOCAL_MODEL_FILENAME))
}

fn part_path(target: &std::path::Path) -> PathBuf {
    let mut name = target.file_name().unwrap_or_default().to_os_string();
    name.push(".part");
    target.with_file_name(name)
}

pub fn find_llama_server(app: &AppHandle) -> Option<PathBuf> {
    if let Ok(res_dir) = app.path().resource_dir() {
        let direct = res_dir.join("llama").join("llama-server.exe");
        if direct.is_file() {
            return Some(direct);
        }
        let nested = res_dir
            .join("resources")
            .join("llama")
            .join("llama-server.exe");
        if nested.is_file() {
            return Some(nested);
        }
    }

    let dev = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("resources")
        .join("llama")
        .join("llama-server.exe");
    if dev.is_file() {
        return Some(dev);
    }

    None
}

pub fn compute_threads(available: usize) -> usize {
    (available / 2).clamp(2, 8)
}

async fn download_model_file(
    app: &AppHandle,
    inner_arc: &Arc<Mutex<ManagerInner>>,
    cancel_flag: &Arc<AtomicBool>,
    dest: &std::path::Path,
) -> Result<bool, String> {
    if let Some(parent) = dest.parent() {
        fs::create_dir_all(parent)
            .map_err(|e| format!("Failed to create models folder: {e}"))?;
    }

    let tmp_path = part_path(dest);
    let _ = fs::remove_file(&tmp_path);

    // No total timeout because downloading ~2 GB can take several minutes.
    let client = Client::builder()
        .connect_timeout(Duration::from_secs(15))
        .read_timeout(Duration::from_secs(60))
        .build()
        .map_err(|e| format!("Failed to create download client: {e}"))?;

    let mut resp = client
        .get(LOCAL_MODEL_URL)
        .send()
        .await
        .map_err(|e| format!("Failed to start model download: {e}"))?;

    if !resp.status().is_success() {
        return Err(format!(
            "Model download failed with HTTP {}",
            resp.status().as_u16()
        ));
    }

    let total_bytes = resp
        .content_length()
        .filter(|&n| n > 0)
        .unwrap_or(LOCAL_MODEL_EXPECTED_BYTES);

    {
        let mut inner = inner_arc.lock().unwrap_or_else(|e| e.into_inner());
        inner.status.total_bytes = total_bytes;
        inner.status.downloaded_bytes = 0;
        let snap = inner.status.clone();
        drop(inner);
        emit_status(app, &snap);
    }

    let mut file =
        File::create(&tmp_path).map_err(|e| format!("Failed to create temp model file: {e}"))?;

    let mut downloaded: u64 = 0;
    let mut last_emit = Instant::now();

    loop {
        if cancel_flag.load(Ordering::SeqCst) {
            drop(file);
            let _ = fs::remove_file(&tmp_path);
            return Ok(false);
        }

        let chunk = match resp.chunk().await {
            Ok(Some(bytes)) => bytes,
            Ok(None) => break,
            Err(e) => {
                drop(file);
                let _ = fs::remove_file(&tmp_path);
                return Err(format!("Model download interrupted: {e}"));
            }
        };

        if let Err(e) = file.write_all(&chunk) {
            drop(file);
            let _ = fs::remove_file(&tmp_path);
            return Err(format!("Failed writing model file: {e}"));
        }

        downloaded += chunk.len() as u64;
        if last_emit.elapsed() >= Duration::from_millis(250) {
            let snap = {
                let mut inner = inner_arc.lock().unwrap_or_else(|e| e.into_inner());
                inner.status.downloaded_bytes = downloaded;
                inner.status.total_bytes = total_bytes;
                inner.status.clone()
            };
            emit_status(app, &snap);
            last_emit = Instant::now();
        }
    }

    file.flush()
        .map_err(|e| format!("Failed flushing model file: {e}"))?;
    drop(file);

    if downloaded < MIN_VALID_MODEL_BYTES {
        let _ = fs::remove_file(&tmp_path);
        return Err("Downloaded model file was incomplete.".to_string());
    }

    if dest.exists() {
        let _ = fs::remove_file(dest);
    }
    fs::rename(&tmp_path, dest)
        .map_err(|e| format!("Failed moving model into place: {e}"))?;

    let snap = {
        let mut inner = inner_arc.lock().unwrap_or_else(|e| e.into_inner());
        inner.status.downloaded_bytes = downloaded;
        inner.status.total_bytes = downloaded;
        inner.status.clone()
    };
    emit_status(app, &snap);

    Ok(true)
}

async fn check_health(client: &Client) -> bool {
    match client.get(LOCAL_LLM_HEALTH_URL).send().await {
        Ok(resp) => resp.status().is_success(),
        Err(_) => false,
    }
}

async fn check_running_model_matches(client: &Client) -> bool {
    if !check_health(client).await {
        return false;
    }
    let Ok(resp) = client.get(LOCAL_LLM_PROPS_URL).send().await else {
        return false;
    };
    if !resp.status().is_success() {
        return false;
    }
    let Ok(json) = resp.json::<serde_json::Value>().await else {
        return false;
    };
    json.get("model_alias")
        .and_then(|v| v.as_str())
        .map(|alias| alias == LOCAL_MODEL_ID)
        .unwrap_or(false)
}

async fn start_server_inner(
    inner_arc: &Arc<Mutex<ManagerInner>>,
    server_exe: &std::path::Path,
    model_file: &std::path::Path,
) -> Result<(), String> {
    let health_client = Client::builder()
        .connect_timeout(Duration::from_millis(800))
        .timeout(Duration::from_secs(2))
        .build()
        .map_err(|e| format!("Failed to create health client: {e}"))?;

    if check_running_model_matches(&health_client).await {
        return Ok(());
    }

    let threads = compute_threads(
        std::thread::available_parallelism()
            .map(|n| n.get())
            .unwrap_or(4),
    );

    let mut cmd = Command::new(server_exe);
    cmd.arg("--model")
        .arg(model_file)
        .arg("--alias")
        .arg(LOCAL_MODEL_ID)
        .arg("--host")
        .arg("127.0.0.1")
        .arg("--port")
        .arg(LOCAL_LLM_PORT.to_string())
        .arg("--ctx-size")
        .arg("4096")
        .arg("--parallel")
        .arg("1")
        .arg("--flash-attn")
        .arg("on")
        .arg("--cache-type-k")
        .arg("q8_0")
        .arg("--cache-type-v")
        .arg("q8_0")
        .arg("--jinja")
        .arg("--no-webui")
        .arg("--threads")
        .arg(threads.to_string())
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());

    if let Some(dir) = server_exe.parent() {
        cmd.current_dir(dir);
    }

    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }

    {
        let mut inner = inner_arc.lock().unwrap_or_else(|e| e.into_inner());
        kill_child(&mut inner.child);
        let child = cmd
            .spawn()
            .map_err(|e| format!("Failed to start llama-server.exe: {e}"))?;
        inner.child = Some(child);
    }

    let deadline = Instant::now() + Duration::from_secs(60);
    while Instant::now() < deadline {
        {
            let mut inner = inner_arc.lock().unwrap_or_else(|e| e.into_inner());
            if let Some(child) = inner.child.as_mut() {
                match child.try_wait() {
                    Ok(Some(status)) => {
                        inner.child = None;
                        return Err(format!(
                            "Built-in llama-server exited early ({status}). Ensure the model finished downloading or try deleting it."
                        ));
                    }
                    Ok(None) => {}
                    Err(e) => {
                        inner.child = None;
                        return Err(format!("Failed checking llama-server status: {e}"));
                    }
                }
            }
        }

        if check_health(&health_client).await {
            return Ok(());
        }
        tokio::time::sleep(Duration::from_millis(500)).await;
    }

    let mut inner = inner_arc.lock().unwrap_or_else(|e| e.into_inner());
    kill_child(&mut inner.child);
    Err("Timed out waiting for built-in llama-server to become ready.".to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn constants_match_local_builtin_contract() {
        assert_eq!(LOCAL_LLM_BASE_URL, "http://127.0.0.1:11435/v1");
        assert_eq!(LOCAL_MODEL_ID, "qwen2.5-1.5b-instruct");
        assert!(LOCAL_MODEL_FILENAME.contains("1.5b"));
        assert!(LOCAL_MODEL_FILENAME.ends_with(".gguf"));
        assert!(LOCAL_MODEL_EXPECTED_BYTES > MIN_VALID_MODEL_BYTES);
    }

    #[test]
    fn compute_threads_clamps_range() {
        assert_eq!(compute_threads(1), 2);
        assert_eq!(compute_threads(4), 2);
        assert_eq!(compute_threads(8), 4);
        assert_eq!(compute_threads(16), 8);
        assert_eq!(compute_threads(32), 8);
    }
}
