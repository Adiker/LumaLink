# SPDX-License-Identifier: GPL-3.0-only
# Run only on a fresh GitHub-hosted Windows image.
param([string]$Artifacts, [string]$Version)
$ErrorActionPreference = 'Stop'
if ($env:RUNNER_ENVIRONMENT -ne 'github-hosted') { throw 'Requires disposable hosted runner' }
$name = 'LumaLinkTest'
$password = ConvertTo-SecureString ("Ll7!" + [guid]::NewGuid().ToString('N')) -AsPlainText -Force
$account = New-LocalUser -Name $name -Password $password
try {
    if ($account.SID -notin (Get-LocalGroupMember -SID 'S-1-5-32-545').SID) {
        Add-LocalGroupMember -SID 'S-1-5-32-545' -Member $account
    }
    $credential = [PSCredential]::new(".\$name", $password)
    $work = New-Item -ItemType Directory -Path "$env:PUBLIC\LumaLinkTest"
    Copy-Item $Artifacts "$work\out" -Recurse
    Copy-Item packaging/test-nsis.ps1, packaging/test-config.json, target/release/examples/ble_probe.exe $work
    $log = "$work\result.log"
    New-Item -ItemType File -Path $log | Out-Null
    $startup = New-Item -ItemType File -Path "$work\startup.json"
    icacls $startup.FullName /grant "$($name):M"
    icacls $work /grant "$($name):(OI)(CI)RX"
    icacls $log /grant "$($name):M"
    $process = Start-Process -FilePath "$PSHOME\pwsh.exe" -Credential $credential -LoadUserProfile `
        -WorkingDirectory $work -PassThru -ArgumentList "-NoProfile -File $work\test-nsis.ps1 $work\out $Version"
    try {
        if (!$process.WaitForExit(480000)) { throw 'Standard user test timed out' }
    } finally {
        Get-Content $log
    }
    if ($process.ExitCode -ne 0) { throw "Standard user test exited $($process.ExitCode)" }
    if ((Get-Content $startup.FullName -Raw | ConvertFrom-Json).Count -ne 60) { throw 'Missing samples' }
    Copy-Item $startup.FullName $Artifacts
} finally {
    Remove-LocalUser -InputObject $account
}
