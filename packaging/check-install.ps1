# BuildWiz runs this after each installation in a disposable Windows runner.
param([Parameter(Mandatory)] [string] $Moment)
$ErrorActionPreference = 'Stop'
if ($Moment -eq 'installed') {
    $program = Join-Path $env:LOCALAPPDATA 'Programs\MailWiz\mailwiz.exe'
    & $program --self-check | Out-Host
    if ($LASTEXITCODE -ne 0) { throw 'Installed MailWiz failed its offline self-check.' }
}
