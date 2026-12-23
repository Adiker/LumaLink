# SPDX-License-Identifier: GPL-3.0-only
param([string]$Artifacts, [string]$Version)
$ErrorActionPreference = 'Stop'
if ($env:GITHUB_ACTIONS -ne 'true') { throw 'Requires a disposable Windows runner' }
$dir = Join-Path $env:LOCALAPPDATA 'Programs\LumaLink'
$settings = Join-Path $env:LOCALAPPDATA 'LumaLink'
$file = Join-Path $settings 'config.json'
$key = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\LumaLink'
$link = Join-Path ([Environment]::GetFolderPath('Programs')) 'LumaLink.lnk'
foreach ($path in @($dir, $settings, $key, $link)) {
    if (Test-Path $path) { throw "Pre-existing path $path" }
}
function Invoke-Setup([string]$Path) {
    $result = Start-Process -FilePath $Path -ArgumentList '/S' -Wait -PassThru
    if ($result.ExitCode -ne 0) { throw "Installer failed $Path" }
}
function Test-Config {
    if ((Get-FileHash $file).Hash -ne $hash) { throw 'Settings changed' }
}
function Test-Install([string]$Release) {
    Invoke-Setup (Join-Path $Artifacts "LumaLink-$Release-x64.exe")
    if ((Get-ItemProperty $key).DisplayVersion -ne $Release) { throw 'Version mismatch' }
    if (!(Test-Path $link)) { throw 'Missing shortcut' }
    if ((& "$dir\lumalink.exe" --version) -ne "LumaLink $Release") { throw 'Wrong binary' }
    foreach ($name in @('COPYING','LICENSES\LED_UNION-MIT.txt','THIRD_PARTY_NOTICES.md','COMPONENTS.tsv','DEPENDENCIES.txt')) {
        if ((Get-Item "$dir\$name").Length -lt 50) { throw "Missing $name" }
    }
    $app = Start-Process "$dir\lumalink.exe" -PassThru
    try {
        for ($i=0; $i -lt 60; $i++) {
            Start-Sleep -Milliseconds 500
            $app.Refresh()
            if ($app.HasExited) { throw 'Early exit' }
            if ($app.MainWindowHandle -ne 0 -and $app.Responding) { break }
        }
        if ($app.MainWindowHandle -eq 0 -or !$app.Responding) { throw 'No responsive GUI' }
        if (!$app.CloseMainWindow() -or !$app.WaitForExit(10000)) { throw 'GUI did not close' }
    } finally { if (!$app.HasExited) { $app.Kill() } }
    Test-Config
    Write-Output "Verified LumaLink $Release GUI, licenses, settings and shortcut"
}
function Remove-Installation {
    Invoke-Setup "$dir\Uninstall.exe"
    foreach ($path in @($dir, $key, $link)) {
        if (Test-Path $path) { throw "Uninstall left $path" }
    }
    Test-Config
}
New-Item -ItemType Directory $settings | Out-Null
Copy-Item packaging/test-config.json $file
$hash = (Get-FileHash $file).Hash
Test-Install "$Version-rc.1"
Test-Install $Version
Remove-Installation
Test-Install $Version
Remove-Installation
