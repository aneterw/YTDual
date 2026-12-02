$ErrorActionPreference = 'Stop'

$projectRoot = Split-Path -Parent $PSScriptRoot
$config = Get-Content -LiteralPath (Join-Path $projectRoot 'src-tauri\tauri.conf.json') -Raw | ConvertFrom-Json
$productName = $config.productName
$version = $config.version
$msiDir = Join-Path $projectRoot 'src-tauri\target\release\bundle\msi'

if (-not (Test-Path -LiteralPath $msiDir)) {
    Write-Host "No MSI directory found: $msiDir"
    exit 0
}

$target = Join-Path $msiDir "${productName}_${version}_x64.msi"
Get-ChildItem -LiteralPath $msiDir -Filter '*.msi' | ForEach-Object {
    if ($_.FullName -ne $target) {
        Move-Item -LiteralPath $_.FullName -Destination $target -Force
        Write-Host "Renamed: $($_.Name) -> $(Split-Path -Leaf $target)"
    }
}

if (Test-Path -LiteralPath $target) {
    Write-Host "MSI ready: $target"
}
