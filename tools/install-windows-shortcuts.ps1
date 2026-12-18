# Run after building the release used by the Windows firewall rule.
$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
$app = Join-Path $root 'target\release\jonglage.exe'
if (-not (Test-Path -LiteralPath $app -PathType Leaf)) {
    throw 'Build the desktop app with Jonglage.cmd first.'
}

# Target the native executable so the shortcuts can be pinned and launch
# without running the compiler on every click.
$shell = New-Object -ComObject WScript.Shell
foreach ($dir in [Environment]::GetFolderPath('Programs'), [Environment]::GetFolderPath('DesktopDirectory')) {
    $path = Join-Path $dir 'Jonglage.lnk'
    $shortcut = $shell.CreateShortcut($path)
    if ($shortcut.TargetPath -and $shortcut.TargetPath -notin @($app, (Join-Path $root 'Jonglage.cmd'))) {
        throw "Shortcut belongs to a different installation: $path"
    }
    $shortcut.TargetPath = $app
    $shortcut.Arguments = '--launcher'
    $shortcut.WorkingDirectory = $root
    $shortcut.IconLocation = "$app,0"
    $shortcut.WindowStyle = 1
    $shortcut.Description = 'Jonglage'
    $shortcut.Save()
    Write-Output $path
}
