# Zeiko Studio: install the ready-made app on Windows (no build tools needed).
#
#   gh api -H "Accept: application/vnd.github.raw" repos/zainalshanan/zeiko/contents/install-app.ps1 | Out-String | iex
#
# Downloads the latest Windows installer from GitHub Releases, installs it for
# the current user (no admin prompt) and opens Zeiko. Downloading it this way
# avoids the SmartScreen warning that a browser download of an unsigned app gets.
#
# Options (environment variables):
#   ZEIKO_INSTALLER   use this local setup .exe instead of downloading
#   ZEIKO_NO_LAUNCH   set to 1 to skip opening Zeiko at the end

# Runs in its own scope so piping it into iex doesn't change settings in (or close) your PowerShell window.
& {
  try {
    $ErrorActionPreference = 'Stop'
    $ProgressPreference = 'SilentlyContinue'
    $Repo = 'zainalshanan/zeiko'
    $Pattern = '*_x64-setup.exe'

    function Say($m)  { Write-Host "==> $m" -ForegroundColor Cyan }
    function Ok($m)   { Write-Host "  + $m" -ForegroundColor Green }
    function Fail($m) { throw $m }

    function GhSignedIn {
      if (-not (Get-Command gh -ErrorAction SilentlyContinue)) { return $false }
      $prev = $ErrorActionPreference; $ErrorActionPreference = 'Continue'
      gh auth status *> $null; $ok = ($LASTEXITCODE -eq 0)
      $ErrorActionPreference = $prev
      return $ok
    }

    Write-Host ''
    Write-Host 'Zeiko Studio installer' -ForegroundColor White
    Write-Host ''

    if (Get-Process -Name 'zeiko-studio', 'zeiko', 'cutroom-studio', 'cutroom' -ErrorAction SilentlyContinue) {
      Fail 'Zeiko is open. Close it (and any Zeiko window in the taskbar), then run this again.'
    }

    $Work = Join-Path $env:TEMP ("zeiko-install-" + [guid]::NewGuid().ToString('N').Substring(0, 8))
    New-Item -ItemType Directory -Force -Path $Work | Out-Null

    try {
      if ($env:ZEIKO_INSTALLER) {
        $Setup = $env:ZEIKO_INSTALLER
        if (-not (Test-Path $Setup)) { Fail "ZEIKO_INSTALLER not found: $Setup" }
        Say "Using local installer $Setup"
      } else {
        Say 'Downloading the latest Zeiko Studio for Windows'
        if (GhSignedIn) {
          $prev = $ErrorActionPreference; $ErrorActionPreference = 'Continue'
          gh release download --repo $Repo --pattern $Pattern --dir $Work --clobber
          $code = $LASTEXITCODE; $ErrorActionPreference = $prev
          if ($code -ne 0) { Fail 'Could not download the installer. Check that a release has been published and that you have access to the repo.' }
        } else {
          try {
            $rel = Invoke-RestMethod -UseBasicParsing -Uri "https://api.github.com/repos/$Repo/releases/latest" -Headers @{ 'User-Agent' = 'zeiko-installer' }
          } catch {
            Fail "Could not reach the release. If the repo is private, install the GitHub CLI and sign in first: winget install GitHub.cli; gh auth login"
          }
          $asset = $rel.assets | Where-Object { $_.name -like $Pattern } | Select-Object -First 1
          if (-not $asset) { Fail 'The latest release has no Windows installer.' }
          Invoke-WebRequest -UseBasicParsing -Uri $asset.browser_download_url -OutFile (Join-Path $Work $asset.name)
        }
        $Setup = Get-ChildItem -Path $Work -Filter '*.exe' | Select-Object -First 1 -ExpandProperty FullName
        if (-not $Setup) { Fail 'Download finished but no installer was found.' }
        Ok ("Downloaded " + (Split-Path $Setup -Leaf))
      }

      # A file downloaded by a script carries no "Mark of the Web", but clear it anyway.
      Unblock-File -Path $Setup -ErrorAction SilentlyContinue

      Say 'Installing (for this user, no admin needed)'
      $p = Start-Process -FilePath $Setup -ArgumentList '/S' -Wait -PassThru
      if ($p.ExitCode -ne 0) { Fail "The installer exited with code $($p.ExitCode)." }

      $InstallDir = Join-Path $env:LOCALAPPDATA 'Zeiko Studio'
      $App = Get-ChildItem -Path $InstallDir -Filter 'zeiko-studio.exe' -ErrorAction SilentlyContinue | Select-Object -First 1 -ExpandProperty FullName
      if (-not $App) {
        # Releases from before the rename install as Cutroom Studio.
        $OldDir = Join-Path $env:LOCALAPPDATA 'Cutroom Studio'
        $App = Get-ChildItem -Path $OldDir -Filter 'cutroom-studio.exe' -ErrorAction SilentlyContinue | Select-Object -First 1 -ExpandProperty FullName
        if ($App) { $InstallDir = $OldDir }
      }
      if (-not $App) { Fail "Install finished but Zeiko wasn't found in $InstallDir." }
      Ok "Installed to $InstallDir"
    } finally {
      Remove-Item -Recurse -Force $Work -ErrorAction SilentlyContinue
    }

    $Workspace = if ($env:ZEIKO_HOME) { $env:ZEIKO_HOME }
        elseif ($env:CUTROOM_HOME) { $env:CUTROOM_HOME }
        elseif (-not (Test-Path (Join-Path $HOME 'Zeiko')) -and (Test-Path (Join-Path $HOME 'Cutroom'))) { Join-Path $HOME 'Cutroom' }
        else { Join-Path $HOME 'Zeiko' }
    Write-Host ''
    Write-Host 'Zeiko Studio is installed.' -ForegroundColor Green
    Write-Host '  Open it from:  Start menu or Desktop -> Zeiko Studio'
    Write-Host "  Projects:      $Workspace\projects"
    Write-Host '  First run:     pick your AI director (Claude Code, Antigravity or Codex) and'
    Write-Host '                 press "Install everything" to add FFmpeg and the other tools.'
    Write-Host ''

    if ($env:ZEIKO_NO_LAUNCH -ne '1') {
      Say 'Opening Zeiko'
      Start-Process -FilePath $App
    }
  } catch {
    Write-Host "  x $($_.Exception.Message)" -ForegroundColor Red
  }
}
