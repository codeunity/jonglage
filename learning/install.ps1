# Local, user-scoped Python for the offline teaching tools. No PATH or registry changes.
param([switch]$Vision)
$ErrorActionPreference = 'Stop'
$root = Join-Path $env:LOCALAPPDATA 'Jonglage'
$runtime = Join-Path $root 'calibration-py-3.13.17'
$python = Join-Path $runtime 'tools\python.exe'
$venv = Join-Path $root 'learning-env'
$solver = Join-Path $venv 'Scripts\python.exe'
if (-not (Test-Path -LiteralPath $python)) {
    $package = Join-Path $env:TEMP ("jonglage-" + [guid]::NewGuid().ToString() + ".zip")
    try {
        Invoke-WebRequest -UseBasicParsing -Uri 'https://api.nuget.org/v3-flatcontainer/python/3.13.17/python.3.13.17.nupkg' -OutFile $package
        if ((Get-FileHash -LiteralPath $package -Algorithm SHA256).Hash -ne 'DCE409744B088F94C6E37BA41F8100C384C27E029E843237364C602D30D475E5') {
            throw 'Unexpected Python package. Installation cancelled.'
        }
        Expand-Archive -LiteralPath $package -DestinationPath $runtime
    } finally {
        if (Test-Path -LiteralPath $package) { Remove-Item -LiteralPath $package }
    }
}
if (-not (Test-Path -LiteralPath $solver)) {
    & $python -m venv $venv
    if ($LASTEXITCODE -ne 0) { throw 'Unable to create the Jonglage learning environment.' }
}
& $solver -m pip install --only-binary=:all: --disable-pip-version-check -r (Join-Path $PSScriptRoot 'requirements.txt')
if ($LASTEXITCODE -ne 0) { throw 'Unable to install learning dependencies.' }
& $solver -c "import cv2, sklearn, scipy.optimize; from PySide6 import QtWidgets; assert cv2.currentUIFramework()"
if ($LASTEXITCODE -ne 0) { throw 'Cannot load the installed learning dependencies.' }
Write-Output "Jonglage learning ready at $solver"
if ($Vision) {
    & $solver -m pip install --only-binary=:all: --disable-pip-version-check 'mediapipe==1.5.0' -r (Join-Path $PSScriptRoot 'requirements.txt')
    if ($LASTEXITCODE -ne 0) { throw 'Unable to install MediaPipe.' }
    $models = Join-Path $root 'learning-assets'
    New-Item -ItemType Directory -Force -Path $models | Out-Null
    $full = Join-Path $models 'pose_landmarker_full.task'
    if (-not (Test-Path -LiteralPath $full)) {
        Invoke-WebRequest -UseBasicParsing -Uri 'https://storage.googleapis.com/mediapipe-models/pose_landmarker/pose_landmarker_full/float16/1/pose_landmarker_full.task' -OutFile $full
    }
    if ((Get-FileHash -LiteralPath $full -Algorithm SHA256).Hash -ne '5134A3AAD27A58B93DA0088D431F366DA362B44E3CCFBE3462B3827A839011B1') {
        throw 'Unexpected Pose Landmarker Full file. Verify the local copy before running Vision.'
    }
    Write-Output "Optional vision comparisons ready at $full"
}
