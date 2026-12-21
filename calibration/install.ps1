# Local, user-scoped Python for the offline board solver. No PATH or registry changes.
$ErrorActionPreference = 'Stop'
$root = Join-Path $env:LOCALAPPDATA 'Jonglage'
$runtime = Join-Path $root 'calibration-py-3.13.17'
$python = Join-Path $runtime 'tools\python.exe'
$venv = Join-Path $root 'calibration-env'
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
    if ($LASTEXITCODE -ne 0) { throw 'Unable to create the Jonglage calibration environment.' }
}
& $solver -m pip install --only-binary=:all: --disable-pip-version-check -r (Join-Path $PSScriptRoot 'requirements.txt')
if ($LASTEXITCODE -ne 0) { throw 'Unable to install calibration dependencies.' }
& $solver -c "import cv2, scipy.optimize; assert hasattr(cv2.aruco, 'CharucoDetector')"
if ($LASTEXITCODE -ne 0) { throw 'Cannot load the installed calibration dependencies.' }
Write-Output "Jonglage calibration ready at $solver"
