# SPDX-License-Identifier: GPL-3.0-only
param([string]$Artifacts, [string]$Version)
$ErrorActionPreference = 'Stop'
Set-Location $PSScriptRoot
Start-Transcript -Path "$PSScriptRoot\result.log" -Append | Out-Null
$identity = [Security.Principal.WindowsIdentity]::GetCurrent()
if ($identity.Name -notlike '*\LumaLinkTest' -or
    [Security.Principal.WindowsPrincipal]::new($identity).IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)) {
    throw 'Requires the disposable standard account'
}
# Start-Process -Credential can inherit runneradmin's environment even with
# -LoadUserProfile. Resolve the profile associated with the actual token.
$sid = $identity.User.Value
$profileKey = "HKLM:\SOFTWARE\Microsoft\Windows NT\CurrentVersion\ProfileList\$sid"
$env:USERPROFILE = (Get-ItemProperty $profileKey).ProfileImagePath
$env:USERNAME = 'LumaLinkTest'
$env:HOMEDRIVE = $env:USERPROFILE.Substring(0, 2)
$env:HOMEPATH = $env:USERPROFILE.Substring(2)
$env:APPDATA = Join-Path $env:USERPROFILE 'AppData\Roaming'
$env:LOCALAPPDATA = Join-Path $env:USERPROFILE 'AppData\Local'
$env:TEMP = $env:TMP = Join-Path $env:LOCALAPPDATA 'Temp'
New-Item $env:TEMP -ItemType Directory -Force | Out-Null
Write-Output 'Verified standard user token'
$diagnostic = & .\ble_probe.exe 2>&1 | Out-String
if ($LASTEXITCODE -ne 1 -or $diagnostic -notmatch 'Brak aktywnego adaptera Bluetooth') {
    throw "Unexpected radio diagnostic $diagnostic"
}
Write-Output 'Verified missing Bluetooth adapter via WinRT'
$dir = Join-Path $env:LOCALAPPDATA 'Programs\LumaLink'
$settings = Join-Path $env:LOCALAPPDATA 'LumaLink'
$file = Join-Path $settings 'config.json'
$key = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\LumaLink'
$programs = Join-Path $env:APPDATA 'Microsoft\Windows\Start Menu\Programs'
New-Item $programs -ItemType Directory -Force | Out-Null
$link = Join-Path $programs 'LumaLink.lnk'
foreach ($path in @($dir, $settings, $key, $link)) {
    if (Test-Path $path) { throw "Pre-existing path $path" }
}
# Process.MainWindowHandle can refer to a console or a helper window.
Add-Type -TypeDefinition @'
using System;
using System.Runtime.InteropServices;
public static class PackageWindow {
    [DllImport("user32.dll", CharSet = CharSet.Unicode)]
    static extern IntPtr FindWindowEx(IntPtr parent, IntPtr previous, string cls, string name);
    [DllImport("user32.dll")]
    static extern uint GetWindowThreadProcessId(IntPtr handle, out uint pid);
    [DllImport("user32.dll")]
    static extern bool IsWindowVisible(IntPtr handle);
    [DllImport("user32.dll")]
    static extern bool PostMessage(IntPtr handle, uint msg, IntPtr w, IntPtr l);
    public static IntPtr Find(uint pid) {
        IntPtr h = IntPtr.Zero;
        while ((h = FindWindowEx(IntPtr.Zero, h, null, "LumaLink")) != IntPtr.Zero) {
            uint owner;
            GetWindowThreadProcessId(h, out owner);
            if (owner == pid && IsWindowVisible(h)) return h;
        }
        return IntPtr.Zero;
    }
    public static bool Close(IntPtr handle) {
        return PostMessage(handle, 0x0010, IntPtr.Zero, IntPtr.Zero);
    }
}
'@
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
    $app = Start-Process "$dir\lumalink.exe" -NoNewWindow -PassThru
    try {
        for ($i=0; $i -lt 60; $i++) {
            Start-Sleep -Milliseconds 500
            $app.Refresh()
            if ($app.HasExited) { throw 'Early exit' }
            $window = [PackageWindow]::Find($app.Id)
            if ($window -ne [IntPtr]::Zero -and $app.Responding) { break }
        }
        if ($window -eq [IntPtr]::Zero -or !$app.Responding) { throw 'No responsive GUI' }
        Start-Sleep -Seconds 1
        if (![PackageWindow]::Close($window)) { throw 'WM_CLOSE failed' }
        if (!$app.WaitForExit(20000)) { throw 'GUI did not close' }
        if ($app.ExitCode -ne 0) { throw "GUI exit code $($app.ExitCode)" }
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
Copy-Item test-config.json $file
$hash = (Get-FileHash $file).Hash
Test-Install "$Version-rc.1"
Test-Install $Version
Remove-Installation
Test-Install $Version
Remove-Installation
Write-Output 'Verified uninstall, reinstall and retained settings'
Stop-Transcript | Out-Null
