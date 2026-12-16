# Cutroom setup for Windows: installs the build tools, builds everything, then downloads FFmpeg,
# the headless browser and the transcription engine into .runtime\. Safe to re-run.
#   powershell -ExecutionPolicy Bypass -File scripts\setup.ps1      (or double-click Setup.cmd)
$ErrorActionPreference = 'Stop'
$ProgressPreference = 'SilentlyContinue'
$Root = Split-Path -Parent $PSScriptRoot
Set-Location $Root

function Say($msg) { Write-Host "`n==> $msg" -ForegroundColor Magenta }
function Fail($msg) { Write-Host "`nx $msg" -ForegroundColor Red; exit 1 }
# External programs report failure through their exit code. Many (cargo, git, npm) also write progress
# to stderr, which Windows PowerShell 5.1 turns into terminating errors under 'Stop' when output is
# redirected to a log. So inside these helpers errors don't stop the script; the exit code does.
function Exec([string]$file, [string[]]$argv) {
  $ErrorActionPreference = 'Continue'
  & $file @argv
  if ($LASTEXITCODE -ne 0) { Fail "$file $($argv -join ' ') failed (exit $LASTEXITCODE)" }
}
function Refresh-Path {
  $machine = [Environment]::GetEnvironmentVariable('Path', 'Machine')
  $user = [Environment]::GetEnvironmentVariable('Path', 'User')
  $env:Path = "$Root\.runtime\node;$env:USERPROFILE\.cargo\bin;$machine;$user"
}
function Has($cmd) { [bool](Get-Command $cmd -ErrorAction SilentlyContinue) }
function Winget-Install([string]$id, [string[]]$extra = @()) {
  $ErrorActionPreference = 'Continue'
  if (-not (Has 'winget')) { Fail "winget isn't available. Install 'App Installer' from the Microsoft Store, then re-run." }
  & winget install --id $id -e --accept-source-agreements --accept-package-agreements @extra
  if ($LASTEXITCODE -ne 0 -and $LASTEXITCODE -ne -1978335189) { Fail "winget couldn't install $id" }
  Refresh-Path
}

Refresh-Path

# The Rust build creates files about 145 characters below this folder, and the Microsoft linker can't
# open paths over 260 characters. Stop early with a clear message instead of a linker error later.
if ($Root.Length -gt 100) {
  Fail "This folder's path is too long for the Windows build tools ($($Root.Length) characters):`n  $Root`nMove the folder somewhere shorter, such as $env:USERPROFILE\Cutroom-src, then run setup again."
}

# Rebuilding replaces the app's files, which Windows can't do while Cutroom is open.
$running = Get-Process -ErrorAction SilentlyContinue | Where-Object { $_.ProcessName -match '^cutroom' -and $_.Path -and $_.Path.StartsWith($Root, [StringComparison]::OrdinalIgnoreCase) }
if ($running) { Fail "Cutroom is open. Close it (and any Cutroom window in the taskbar), then run setup again." }

# 1. C++ build tools (Rust needs the MSVC linker) ------------------------------------------------
$vswhere = "${env:ProgramFiles(x86)}\Microsoft Visual Studio\Installer\vswhere.exe"
$hasMsvc = (Test-Path $vswhere) -and (& $vswhere -products * -requires Microsoft.VisualStudio.Component.VC.Tools.x86.x64 -property installationPath)
if (-not $hasMsvc) {
  Say "Installing Visual Studio C++ Build Tools (needed by Rust; a few GB, approve the admin prompt)"
  Winget-Install 'Microsoft.VisualStudio.2022.BuildTools' @('--override', '--wait --passive --add Microsoft.VisualStudio.Workload.VCTools --includeRecommended')
}

# 2. Rust ------------------------------------------------------------------------------------------------
if (-not (Has 'cargo')) {
  Say "Installing Rust"
  Winget-Install 'Rustlang.Rustup'
  if (Has 'rustup') { Exec 'rustup' @('default', 'stable') }
}
if (-not (Has 'cargo')) { Fail "Rust didn't install. Open a new terminal and re-run, or install from https://rustup.rs" }

# 3. Node.js 20+ (portable, no admin) --------------------------------------------------------------------
$nodeOk = $false
if (Has 'node') { $nodeOk = [int]((& node -p "process.versions.node.split('.')[0]")) -ge 20 }
if (-not $nodeOk) {
  Say "Installing Node.js 22 (portable, into .runtime\node)"
  $base = 'https://nodejs.org/dist/latest-v22.x'
  $arch = if ($env:PROCESSOR_ARCHITECTURE -eq 'ARM64') { 'arm64' } else { 'x64' }
  $line = (Invoke-WebRequest "$base/SHASUMS256.txt" -UseBasicParsing).Content -split "`n" | Where-Object { $_ -match "win-$arch\.zip$" } | Select-Object -First 1
  $sum, $file = $line.Trim() -split '\s+'
  New-Item -ItemType Directory -Force .runtime | Out-Null
  $zip = ".runtime\$file"
  Invoke-WebRequest "$base/$file" -OutFile $zip -UseBasicParsing
  if ((Get-FileHash $zip -Algorithm SHA256).Hash -ne $sum.ToUpper()) { Fail "Node.js checksum mismatch" }
  if (Test-Path .runtime\node) { Remove-Item -Recurse -Force .runtime\node }
  Expand-Archive $zip -DestinationPath .runtime -Force
  Rename-Item ".runtime\$([IO.Path]::GetFileNameWithoutExtension($file))" 'node'
  Remove-Item $zip
  Refresh-Path
}

# 4. pnpm ------------------------------------------------------------------------------------------------
if (-not (Has 'pnpm')) {
  Say "Installing pnpm"
  Exec 'npm' @('install', '-g', 'pnpm')
  Refresh-Path
  $env:Path = "$env:APPDATA\npm;$env:Path"
}

Write-Host ("  rust  " + (& rustc --version))
Write-Host ("  node  " + (& node --version))
Write-Host ("  pnpm  " + (& pnpm --version))

# 5. Build ---------------------------------------------------------------------------------------------
Say "Installing JavaScript packages"
Exec 'pnpm' @('install')

Say "Building the studio UI and motion-graphics worker"
Exec 'pnpm' @('--filter', '@video-harness/studio', 'build')
Exec 'pnpm' @('--filter', '@video-harness/ts-workers', 'build')

Say "Building the engine and desktop app (first build takes 5-10 minutes)"
Exec 'cargo' @('build', '--release', '--workspace')
Exec 'cargo' @('build', '--release', '--manifest-path', 'apps\desktop\src-tauri\Cargo.toml')

# 6. Runtime programs ---------------------------------------------------------------------------------
Say "Installing FFmpeg, the headless browser and the transcription engine"
Exec "$Root\target\release\cutroom.exe" @('setup')

# 7. Shortcuts + launch ---------------------------------------------------------------------------------
$App = "$Root\apps\desktop\src-tauri\target\release\cutroom-studio.exe"
Say "Adding Cutroom Studio to the Start menu and Desktop"
$shell = New-Object -ComObject WScript.Shell
$places = @(
  [Environment]::GetFolderPath('Desktop'),
  (Join-Path ([Environment]::GetFolderPath('StartMenu')) 'Programs')
)
foreach ($dir in $places) {
  if (-not $dir) { continue }
  $lnk = $shell.CreateShortcut((Join-Path $dir 'Cutroom Studio.lnk'))
  $lnk.TargetPath = $App
  $lnk.WorkingDirectory = $Root
  $lnk.IconLocation = "$App,0"
  $lnk.Description = 'Cutroom Studio'
  $lnk.Save()
}

Say "Cutroom is ready."
Write-Host "    App:       Start menu or Desktop > Cutroom Studio (or double-click Cutroom.cmd)"
Write-Host "    Projects:  $Root\projects"
Write-Host "    AI agent:  pick Claude Code, Antigravity or Codex on the welcome screen"
Write-Host "               (or here: .\target\release\cutroom.exe setup claude   - or agy, codex)"

if (-not $env:CUTROOM_NO_LAUNCH) {
  Say "Opening Cutroom Studio"
  Start-Process -FilePath $App -WorkingDirectory $Root
}
