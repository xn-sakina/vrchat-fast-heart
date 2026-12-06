param(
    [string]$OutputDir = "$PSScriptRoot\..\..\target\release\bundle\windows"
)

$ErrorActionPreference = "Stop"

$RootDir = Resolve-Path "$PSScriptRoot\..\.."
$OutputDir = $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($OutputDir)
$AppDir = Join-Path $OutputDir "VRChat Fast Heart"
$ExeName = "vrchat-fast-heart.exe"

Push-Location $RootDir
try {
    npm ci --prefix assets/chatbox-editor --ignore-scripts --no-audit --no-fund
    if ($LASTEXITCODE -ne 0) {
        throw "npm ci failed with exit code $LASTEXITCODE"
    }
    cargo build --release --bin vrchat-fast-heart
    if ($LASTEXITCODE -ne 0) {
        throw "cargo build failed with exit code $LASTEXITCODE"
    }

    New-Item -ItemType Directory -Force -Path $AppDir | Out-Null
    Copy-Item -Force -Path (Join-Path $RootDir "target\release\$ExeName") -Destination (Join-Path $AppDir $ExeName)
    Copy-Item -Force -Path (Join-Path $RootDir "assets\chatbox-editor\third-party.LICENSE") -Destination (Join-Path $AppDir "chatbox-third-party.LICENSE")

    Write-Host "Created $AppDir"
}
finally {
    Pop-Location
}
