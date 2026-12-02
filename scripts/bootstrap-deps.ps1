$ErrorActionPreference = 'Stop'

$projectRoot = Split-Path -Parent $PSScriptRoot
$binDir = Join-Path $projectRoot 'src-tauri\binaries'
$libDir = Join-Path $projectRoot 'src-tauri\lib'

New-Item -ItemType Directory -Path $binDir -Force | Out-Null
New-Item -ItemType Directory -Path $libDir -Force | Out-Null

$scriptSource = Join-Path (Split-Path -Parent $projectRoot) 'YTPlayer_Dual.py'
$scriptTarget = Join-Path $projectRoot 'src-tauri\resources\YTPlayer_Dual.py'
if (Test-Path -LiteralPath $scriptSource) {
    Copy-Item -LiteralPath $scriptSource -Destination $scriptTarget -Force
    Write-Host 'YTPlayer_Dual.py copied to resources.'
}

$ytdlpPath = Join-Path $binDir 'yt-dlp.exe'
if (-not (Test-Path -LiteralPath $ytdlpPath)) {
    Write-Host 'Downloading yt-dlp.exe ...'
    Invoke-WebRequest -Uri 'https://github.com/yt-dlp/yt-dlp/releases/latest/download/yt-dlp.exe' -OutFile $ytdlpPath
} else {
    Write-Host 'yt-dlp.exe already exists, skipping.'
}

Write-Host 'Setting up libmpv libraries (this downloads libmpv-wrapper.dll and libmpv-2.dll) ...'
Push-Location $projectRoot
try {
    npx tauri-plugin-libmpv-api setup-lib
} finally {
    Pop-Location
}

$missing = @()
if (-not (Test-Path -LiteralPath $ytdlpPath)) { $missing += 'yt-dlp.exe' }
if (-not (Get-ChildItem -LiteralPath $libDir -Filter 'libmpv*.dll' -ErrorAction SilentlyContinue)) {
    $missing += 'libmpv-wrapper.dll / libmpv-2.dll'
}

if ($missing.Count -gt 0) {
    Write-Error ("Missing dependencies: " + ($missing -join ', '))
    exit 1
}

Write-Host 'Dependencies ready.'
Write-Host ("  yt-dlp : " + $ytdlpPath)
Write-Host ("  libmpv : " + $libDir)
