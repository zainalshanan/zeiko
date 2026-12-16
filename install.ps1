# Cutroom one-line installer (Windows): downloads the code to %USERPROFILE%\Cutroom-src and runs setup.
#   Private repo (GitHub CLI signed in):
#     gh api -H "Accept: application/vnd.github.raw" repos/zainalshanan/videoharness/contents/install.ps1 | Out-String | iex
#   Public repo:
#     irm https://raw.githubusercontent.com/zainalshanan/videoharness/master/install.ps1 | iex
# Set CUTROOM_SRC to choose another folder, CUTROOM_BRANCH to install another branch.
$ErrorActionPreference = 'Stop'
$Repo = 'zainalshanan/videoharness'
$Branch = if ($env:CUTROOM_BRANCH) { $env:CUTROOM_BRANCH } else { 'master' }
$Dest = if ($env:CUTROOM_SRC) { $env:CUTROOM_SRC } else { Join-Path $env:USERPROFILE 'Cutroom-src' }

function Say($msg) { Write-Host "`n==> $msg" -ForegroundColor Magenta }
function Has($cmd) { [bool](Get-Command $cmd -ErrorAction SilentlyContinue) }
function GhSignedIn {
  if (-not (Has 'gh')) { return $false }
  $old = $ErrorActionPreference; $ErrorActionPreference = 'Continue'
  & gh auth status *> $null
  $ok = ($LASTEXITCODE -eq 0)
  $ErrorActionPreference = $old
  return $ok
}

if (Test-Path (Join-Path $Dest 'scripts\setup.ps1')) {
  Say "Updating the code in $Dest"
  if ((Test-Path (Join-Path $Dest '.git')) -and (Has 'git')) { & git -C $Dest pull --ff-only }
} elseif (GhSignedIn) {
  Say "Downloading Cutroom to $Dest"
  & gh repo clone $Repo $Dest -- --branch $Branch
  if ($LASTEXITCODE -ne 0) { throw "Couldn't download the code with gh." }
} elseif (Has 'git') {
  Say "Downloading Cutroom to $Dest"
  & git clone --branch $Branch "https://github.com/$Repo.git" $Dest
  if ($LASTEXITCODE -ne 0) { throw "Couldn't download the code. If the repo is private, sign in with 'gh auth login' first, or download the ZIP from GitHub and double-click Setup.cmd inside it." }
} else {
  Say "Downloading Cutroom to $Dest (ZIP)"
  $zip = Join-Path $env:TEMP 'cutroom-src.zip'
  Invoke-WebRequest "https://github.com/$Repo/archive/refs/heads/$Branch.zip" -OutFile $zip -UseBasicParsing
  $tmp = Join-Path $env:TEMP 'cutroom-src'
  if (Test-Path $tmp) { Remove-Item -Recurse -Force $tmp }
  Expand-Archive $zip -DestinationPath $tmp
  Move-Item (Get-ChildItem $tmp | Select-Object -First 1).FullName $Dest
  Remove-Item $zip
}

& powershell -NoProfile -ExecutionPolicy Bypass -File (Join-Path $Dest 'scripts\setup.ps1')
