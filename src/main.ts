import { invoke } from "@tauri-apps/api/core";
import "./styles.css";

interface BridgeStatus {
  connected: boolean;
  worldName?: string | null;
  modVersion?: string | null;
  url?: string | null;
  error?: string | null;
}

interface ModInstallStatus {
  modsDir: string;
  installed: boolean;
  enabled: boolean;
  installedSize?: number | null;
  bundledSize: number;
  upToDate: boolean;
}

interface Settings {
  baseUrl: string;
  model: string;
  apiKey: string;
}

interface ToolCallLog {
  name: string;
  ok: boolean;
  summary: string;
}

interface QuickAction {
  label: string;
  x: number;
  y: number;
}

interface OverlapSummary {
  totalManMade: number;
  chests: number;
  houseWalls: number;
  furniture: number;
  buildingBlocks: number;
  townNpcs: number;
  sampleTypes: string[];
}

interface PendingConfirmation {
  id: string;
  title: string;
  message: string;
  x: number;
  y: number;
  width: number;
  height: number;
  overlap: OverlapSummary;
  payload: Record<string, unknown>;
}

interface ChatResponse {
  reply: string;
  toolCalls: ToolCallLog[];
  quickActions: QuickAction[];
  pendingConfirmation?: PendingConfirmation | null;
}

interface UiMessage {
  role: "user" | "assistant";
  content: string;
  error?: boolean;
  toolCalls?: ToolCallLog[];
  quickActions?: QuickAction[];
  pending?: PendingConfirmation | null;
  confirmState?: "open" | "confirmed" | "cancelled";
}

const QUICK_CHIPS = [
  "Find Shimmer",
  "Where is Sunken Sea?",
  "Search chests for potions",
  "Build an arena here",
];

let bridgeStatus: BridgeStatus = { connected: false };
let modStatus: ModInstallStatus | null = null;
let settings: Settings = {
  baseUrl: "http://127.0.0.1:11434/v1",
  model: "qwen2.5:3b",
  apiKey: "",
};
let messages: UiMessage[] = [];
let sending = false;
let settingsOpen = false;
let testStatus = "";
let testOk: boolean | null = null;
let toastTimer: number | null = null;
let toastText = "";
let toastError = false;

const root = document.getElementById("app") as HTMLDivElement;

function el<K extends keyof HTMLElementTagNameMap>(
  tag: K,
  className?: string,
  text?: string
): HTMLElementTagNameMap[K] {
  const node = document.createElement(tag);
  if (className) node.className = className;
  if (text !== undefined) node.textContent = text;
  return node;
}

function showToast(text: string, isError = false) {
  toastText = text;
  toastError = isError;
  renderToast();
  if (toastTimer !== null) window.clearTimeout(toastTimer);
  toastTimer = window.setTimeout(() => {
    toastText = "";
    renderToast();
  }, 3200);
}

function renderToast() {
  const existing = document.querySelector(".toast");
  if (existing) existing.remove();
  if (!toastText) return;
  const node = el("div", toastError ? "toast error" : "toast", toastText);
  document.body.appendChild(node);
}

function formatOverlapMeta(o: OverlapSummary): string {
  const parts: string[] = [];
  if (o.chests > 0) parts.push(`${o.chests} chest(s)`);
  if (o.houseWalls > 0) parts.push(`${o.houseWalls} house wall(s)`);
  if (o.furniture > 0) parts.push(`${o.furniture} furniture`);
  if (o.buildingBlocks > 0) parts.push(`${o.buildingBlocks} building block(s)`);
  if (o.townNpcs > 0) parts.push(`${o.townNpcs} town NPC(s)`);
  let text = parts.join(", ");
  if (o.sampleTypes && o.sampleTypes.length > 0) {
    const suffix = o.sampleTypes.slice(0, 5).join(", ");
    text = text ? `${text} (${suffix})` : suffix;
  }
  return text || "Man-made tiles detected in this region.";
}

function render() {
  const scrollEl = root.querySelector(".chat-area") as HTMLDivElement | null;
  const prevInput = root.querySelector(".composer textarea") as HTMLTextAreaElement | null;
  const draft = prevInput ? prevInput.value : "";
  const hadFocus = prevInput === document.activeElement;
  const wasNearBottom =
    !scrollEl || scrollEl.scrollHeight - scrollEl.scrollTop - scrollEl.clientHeight < 80;

  root.innerHTML = "";
  const app = el("div", "app");

  // Top bar
  const topbar = el("header", "topbar");
  const brandGroup = el("div", "brand-group");
  brandGroup.appendChild(el("div", "brand", "Terra Pilot"));

  const statusPill = el("div", bridgeStatus.connected ? "status-pill connected" : "status-pill");
  statusPill.title = bridgeStatus.error || (bridgeStatus.url ?? "Waiting for tModLoader");
  statusPill.appendChild(el("span", "dot"));
  const statusLabel = bridgeStatus.connected
    ? bridgeStatus.worldName || "Connected"
    : "Bridge offline";
  statusPill.appendChild(el("span", undefined, statusLabel));
  brandGroup.appendChild(statusPill);
  topbar.appendChild(brandGroup);

  const actions = el("div", "topbar-actions");
  const installBtn = el("button");
  if (modStatus?.installed && modStatus.enabled && modStatus.upToDate) {
    installBtn.className = "installed";
    installBtn.textContent = "Mod Installed";
    installBtn.title = `Installed at ${modStatus.modsDir}`;
  } else if (modStatus?.installed && !modStatus.upToDate) {
    installBtn.className = "warn";
    installBtn.textContent = "Update Mod";
  } else {
    installBtn.className = "primary";
    installBtn.textContent = "Install Mod";
  }
  installBtn.addEventListener("click", handleInstallMod);
  actions.appendChild(installBtn);

  const undoBtn = el("button", undefined, "Undo");
  undoBtn.disabled = !bridgeStatus.connected;
  undoBtn.title = "Undo the last build";
  undoBtn.addEventListener("click", handleQuickUndo);
  actions.appendChild(undoBtn);

  const settingsBtn = el("button", undefined, "Settings");
  settingsBtn.addEventListener("click", openSettings);
  actions.appendChild(settingsBtn);

  topbar.appendChild(actions);
  app.appendChild(topbar);

  // Chat area
  const chat = el("main", "chat-area");
  if (messages.length === 0) {
    const empty = el("div", "empty-state");
    empty.appendChild(el("h1", undefined, "Live Terraria helper"));
    empty.appendChild(
      el(
        "p",
        undefined,
        "Ask where a biome or item is, teleport, give items, or build arenas with overlap checks."
      )
    );
    const chips = el("div", "chips");
    for (const label of QUICK_CHIPS) {
      const chip = el("button", "chip", label);
      chip.addEventListener("click", () => sendPrompt(label));
      chips.appendChild(chip);
    }
    empty.appendChild(chips);
    chat.appendChild(empty);
  } else {
    for (let i = 0; i < messages.length; i++) {
      const msg = messages[i];
      const wrap = el(
        "div",
        msg.role === "user"
          ? "msg user"
          : msg.error
            ? "msg assistant error"
            : "msg assistant"
      );

      if (msg.toolCalls && msg.toolCalls.length > 0) {
        const pills = el("div", "pills");
        for (const tc of msg.toolCalls) {
          const pill = el("span", tc.ok ? "pill ok" : "pill err", `${tc.name}: ${tc.summary}`);
          pills.appendChild(pill);
        }
        wrap.appendChild(pills);
      }

      wrap.appendChild(el("div", "bubble", msg.content));

      if (msg.quickActions && msg.quickActions.length > 0) {
        const qaWrap = el("div", "quick-actions");
        for (const qa of msg.quickActions) {
          const btn = el("button", "quick-btn", qa.label);
          btn.addEventListener("click", () => handleQuickTeleport(qa));
          qaWrap.appendChild(btn);
        }
        wrap.appendChild(qaWrap);
      }

      if (msg.pending && msg.confirmState === "open") {
        const card = el("div", "confirm-card");
        card.appendChild(el("div", "confirm-title", msg.pending.title));
        card.appendChild(el("div", "confirm-detail", msg.pending.message));
        card.appendChild(el("div", "confirm-meta", formatOverlapMeta(msg.pending.overlap)));
        const btnRow = el("div", "confirm-actions");
        const buildBtn = el("button", "warn", "Build anyway");
        buildBtn.addEventListener("click", () => handleConfirmArena(i));
        const cancelBtn = el("button", undefined, "Cancel");
        cancelBtn.addEventListener("click", () => handleCancelArena(i));
        btnRow.appendChild(buildBtn);
        btnRow.appendChild(cancelBtn);
        card.appendChild(btnRow);
        wrap.appendChild(card);
      } else if (msg.pending && msg.confirmState === "confirmed") {
        wrap.appendChild(el("span", "pill ok", "Arena confirmed and built"));
      } else if (msg.pending && msg.confirmState === "cancelled") {
        wrap.appendChild(el("span", "pill", "Arena build cancelled"));
      }

      chat.appendChild(wrap);
    }

    if (sending) {
      chat.appendChild(el("div", "thinking", "Thinking..."));
    }
  }
  app.appendChild(chat);

  // Composer
  const composer = el("form", "composer");
  const textarea = el("textarea");
  textarea.rows = 1;
  textarea.placeholder = "Ask about biomes, chests, items, teleports, or arenas...";
  textarea.value = draft;
  textarea.disabled = sending;
  textarea.addEventListener("keydown", (e) => {
    if (e.key === "Enter" && !e.shiftKey) {
      e.preventDefault();
      const val = textarea.value.trim();
      if (val && !sending) {
        textarea.value = "";
        sendPrompt(val);
      }
    }
  });
  composer.addEventListener("submit", (e) => {
    e.preventDefault();
    const val = textarea.value.trim();
    if (val && !sending) {
      textarea.value = "";
      sendPrompt(val);
    }
  });

  const sendBtn = el("button", "primary", sending ? "..." : "Send");
  sendBtn.type = "submit";
  sendBtn.disabled = sending;
  composer.appendChild(textarea);
  composer.appendChild(sendBtn);
  app.appendChild(composer);

  root.appendChild(app);

  if (settingsOpen) {
    renderSettingsModal();
  }

  if (wasNearBottom) {
    chat.scrollTop = chat.scrollHeight;
  }
  if (hadFocus && !settingsOpen && !sending) {
    textarea.focus();
  }
  renderToast();
}

function renderSettingsModal() {
  const backdrop = el("div", "backdrop");
  backdrop.addEventListener("click", (e) => {
    if (e.target === backdrop) {
      settingsOpen = false;
      render();
    }
  });

  const modal = el("div", "modal");
  const header = el("div", "modal-header");
  header.appendChild(el("h2", undefined, "LLM Settings"));
  const closeBtn = el("button", undefined, "Close");
  closeBtn.addEventListener("click", () => {
    settingsOpen = false;
    render();
  });
  header.appendChild(closeBtn);
  modal.appendChild(header);

  const presets = el("div", "presets");
  const ollamaBtn = el("button", undefined, "Ollama Local");
  const openRouterBtn = el("button", undefined, "OpenRouter Free");
  presets.appendChild(ollamaBtn);
  presets.appendChild(openRouterBtn);
  modal.appendChild(presets);

  const urlField = el("div", "field");
  urlField.appendChild(el("label", undefined, "Base URL"));
  const urlInput = el("input");
  urlInput.type = "text";
  urlInput.value = settings.baseUrl;
  urlInput.placeholder = "http://127.0.0.1:11434/v1";
  urlField.appendChild(urlInput);
  modal.appendChild(urlField);

  const modelField = el("div", "field");
  modelField.appendChild(el("label", undefined, "Model"));
  const modelInput = el("input");
  modelInput.type = "text";
  modelInput.value = settings.model;
  modelInput.placeholder = "qwen2.5:3b";
  modelField.appendChild(modelInput);
  modal.appendChild(modelField);

  const keyField = el("div", "field");
  keyField.appendChild(el("label", undefined, "API Key (optional for Ollama)"));
  const keyInput = el("input");
  keyInput.type = "password";
  keyInput.value = settings.apiKey;
  keyInput.placeholder = "sk-or-v1-...";
  keyField.appendChild(keyInput);
  modal.appendChild(keyField);

  const statusLine = el(
    "div",
    testOk === true ? "modal-status ok" : testOk === false ? "modal-status err" : "modal-status",
    testStatus
  );
  modal.appendChild(statusLine);

  ollamaBtn.addEventListener("click", () => {
    urlInput.value = "http://127.0.0.1:11434/v1";
    modelInput.value = "qwen2.5:3b";
    statusLine.className = "modal-status";
    statusLine.textContent = "Preset loaded: local Ollama (no API key needed).";
  });

  openRouterBtn.addEventListener("click", () => {
    urlInput.value = "https://openrouter.ai/api/v1";
    modelInput.value = "openrouter/free";
    statusLine.className = "modal-status";
    statusLine.textContent = "Preset loaded: OpenRouter free tier (add your API key).";
  });

  const footer = el("div", "modal-footer");
  const testBtn = el("button", undefined, "Test Connection");
  testBtn.addEventListener("click", async () => {
    testBtn.disabled = true;
    statusLine.className = "modal-status";
    statusLine.textContent = "Testing...";
    try {
      const target: Settings = {
        baseUrl: urlInput.value.trim(),
        model: modelInput.value.trim(),
        apiKey: keyInput.value.trim(),
      };
      const result = await invoke<string>("test_llm_connection", { target });
      testStatus = result;
      testOk = true;
      statusLine.className = "modal-status ok";
      statusLine.textContent = result;
    } catch (err) {
      testStatus = String(err);
      testOk = false;
      statusLine.className = "modal-status err";
      statusLine.textContent = testStatus;
    } finally {
      testBtn.disabled = false;
    }
  });

  const rightBtns = el("div", "modal-footer-right");
  const saveBtn = el("button", "primary", "Save");
  saveBtn.addEventListener("click", async () => {
    try {
      const next: Settings = {
        baseUrl: urlInput.value.trim(),
        model: modelInput.value.trim(),
        apiKey: keyInput.value.trim(),
      };
      settings = await invoke<Settings>("save_settings", { newSettings: next });
      settingsOpen = false;
      showToast("Settings saved");
      render();
    } catch (err) {
      statusLine.className = "modal-status err";
      statusLine.textContent = String(err);
    }
  });
  rightBtns.appendChild(saveBtn);

  footer.appendChild(testBtn);
  footer.appendChild(rightBtns);
  modal.appendChild(footer);
  backdrop.appendChild(modal);
  document.body.appendChild(backdrop);
}

async function openSettings() {
  testStatus = "";
  testOk = null;
  try {
    settings = await invoke<Settings>("get_settings");
  } catch {
    // Keep current defaults
  }
  settingsOpen = true;
  render();
}

async function refreshBridge() {
  try {
    bridgeStatus = await invoke<BridgeStatus>("get_bridge_status");
  } catch (err) {
    bridgeStatus = { connected: false, error: String(err) };
  }
  render();
}

async function refreshModStatus() {
  try {
    modStatus = await invoke<ModInstallStatus>("get_mod_status");
  } catch {
    modStatus = null;
  }
  render();
}

async function handleInstallMod() {
  try {
    modStatus = await invoke<ModInstallStatus>("install_bridge_mod");
    showToast("TerraMcpBridge installed and enabled. Reload mods in tModLoader.");
    render();
  } catch (err) {
    showToast(String(err), true);
  }
}

async function handleQuickUndo() {
  try {
    await invoke("quick_undo");
    showToast("Undid last build");
  } catch (err) {
    showToast(String(err), true);
  }
}

async function handleQuickTeleport(qa: QuickAction) {
  try {
    await invoke("quick_teleport", { x: qa.x, y: qa.y });
    showToast(`Teleported to (${qa.x}, ${qa.y})`);
  } catch (err) {
    showToast(String(err), true);
  }
}

async function handleConfirmArena(index: number) {
  const msg = messages[index];
  if (!msg?.pending) return;
  try {
    await invoke("confirm_build_arena", { payload: msg.pending.payload });
    msg.confirmState = "confirmed";
    showToast("Arena built");
    render();
  } catch (err) {
    showToast(String(err), true);
  }
}

function handleCancelArena(index: number) {
  const msg = messages[index];
  if (!msg?.pending) return;
  msg.confirmState = "cancelled";
  showToast("Arena build cancelled");
  render();
}

async function sendPrompt(text: string) {
  messages.push({ role: "user", content: text });
  sending = true;
  render();

  const history = messages
    .filter((m) => !m.error)
    .map((m) => ({ role: m.role, content: m.content }));

  try {
    const resp = await invoke<ChatResponse>("send_chat", { messages: history });
    messages.push({
      role: "assistant",
      content: resp.reply,
      toolCalls: resp.toolCalls,
      quickActions: resp.quickActions,
      pending: resp.pendingConfirmation ?? null,
      confirmState: resp.pendingConfirmation ? "open" : undefined,
    });
  } catch (err) {
    messages.push({
      role: "assistant",
      content: String(err),
      error: true,
    });
  } finally {
    sending = false;
    render();
  }
}

async function init() {
  render();
  await Promise.all([refreshModStatus(), refreshBridge(), invoke<Settings>("get_settings").then((s) => (settings = s)).catch(() => undefined)]);
  render();
  window.setInterval(refreshBridge, 4000);
}

init();
