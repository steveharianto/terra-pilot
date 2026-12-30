$ErrorActionPreference = "Stop"

$repoRoot = Split-Path -Parent $PSScriptRoot
$targetDir = Join-Path $repoRoot "src-tauri\resources\llama"
$zipUrl = "https://github.com/ggml-org/llama.cpp/releases/download/b13810/llama-b13810-bin-win-cpu-x64.zip"

$tempRoot = Join-Path ([System.IO.Path]::GetTempPath()) ("terra-pilot-llama-" + [System.Guid]::NewGuid().ToString("N"))
$zipPath = Join-Path $tempRoot "llama.zip"
$extractDir = Join-Path $tempRoot "extract"

New-Item -ItemType Directory -Force -Path $targetDir | Out-Null
New-Item -ItemType Directory -Force -Path $extractDir | Out-Null

try {
    Write-Host "Downloading llama.cpp b13810 (win-cpu-x64)..."
    Invoke-WebRequest -Uri $zipUrl -OutFile $zipPath -UseBasicParsing

    Write-Host "Extracting archive..."
    Expand-Archive -Path $zipPath -DestinationPath $extractDir -Force

    # Remove old binaries before copying fresh ones
    Get-ChildItem -Path $targetDir -File | Where-Object { $_.Extension -in @(".exe", ".dll") } | Remove-Item -Force

    $serverExe = Get-ChildItem -Path $extractDir -Recurse -Filter "llama-server.exe" | Select-Object -First 1
    if (-not $serverExe) {
        throw "llama-server.exe was not found in the downloaded archive."
    }
    Copy-Item -Path $serverExe.FullName -Destination (Join-Path $targetDir "llama-server.exe") -Force

    $dlls = Get-ChildItem -Path $extractDir -Recurse -Filter "*.dll"
    foreach ($dll in $dlls) {
        Copy-Item -Path $dll.FullName -Destination (Join-Path $targetDir $dll.Name) -Force
    }

    $destExe = Join-Path $targetDir "llama-server.exe"
    Write-Host "Verifying $destExe --version ..."
    & $destExe --version
    if ($LASTEXITCODE -ne 0) {
        throw "llama-server.exe --version exited with code $LASTEXITCODE"
    }

    $files = Get-ChildItem -Path $targetDir -File | Where-Object { $_.Extension -in @(".exe", ".dll") }
    $totalMB = [math]::Round(($files | Measure-Object -Property Length -Sum).Sum / 1MB, 2)
    Write-Host "Installed $($files.Count) file(s) ($totalMB MB) into $targetDir"
}
finally {
    if (Test-Path $tempRoot) {
        Remove-Item -Path $tempRoot -Recurse -Force -ErrorAction SilentlyContinue
    }
}
