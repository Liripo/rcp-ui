[CmdletBinding(DefaultParameterSetName = 'Install')]
param(
    [Parameter(Mandatory, ParameterSetName = 'Install')]
    [string]$Installer,
    [Parameter(Mandatory, ParameterSetName = 'Verify')]
    [string]$Executable
)

$ErrorActionPreference = 'Stop'
$protocol = 'HKCU:\Software\Classes\rcp-ui'
$uninstallKey = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\io.github.liripo.rcp-ui_is1'

function Assert-ProtocolRegistration([string]$Path) {
    if (!(Test-Path -LiteralPath $Path -PathType Leaf)) {
        throw "Installed executable is missing: $Path"
    }
    if (!(Test-Path -LiteralPath $protocol)) {
        throw 'rcp-ui:// is not registered for the current user.'
    }
    $key = Get-Item -LiteralPath $protocol
    if ($key.GetValueNames() -notcontains 'URL Protocol') {
        throw 'rcp-ui is missing its URL Protocol marker.'
    }
    $command = (Get-Item -LiteralPath "$protocol\shell\open\command").GetValue('')
    if ($command -ne ('"' + $Path + '" "%1"')) {
        throw "Protocol command must quote both the executable and the URL: $command"
    }
    $metadataPath = Join-Path (Split-Path -Parent $Path) 'nsh\app.json'
    $metadata = Get-Content -LiteralPath $metadataPath -Raw | ConvertFrom-Json
    if ($metadata.schemes -notcontains 'rcp-ui') {
        throw 'Installed app metadata does not declare the rcp-ui URL scheme.'
    }
    Write-Output "Verified rcp-ui:// opens $Path with a quoted URL argument."
}

if ($PSCmdlet.ParameterSetName -eq 'Verify') {
    Assert-ProtocolRegistration $Executable
    return
}

# The installation test must not replace an existing user's application or handler.
if ((Test-Path -LiteralPath $uninstallKey) -or (Test-Path -LiteralPath $protocol)) {
    throw 'Run the installation test on a clean Windows user profile, or use -Executable to verify an existing installation.'
}
$setup = (Resolve-Path -LiteralPath $Installer).Path
$root = Join-Path ([IO.Path]::GetTempPath()) ("rcp-ui-installer-" + [guid]::NewGuid())
$directory = Join-Path $root 'RCP UI 中文'
New-Item -ItemType Directory -Path $root | Out-Null
try {
    $process = Start-Process -FilePath $setup -ArgumentList @(
        '/VERYSILENT', '/SUPPRESSMSGBOXES', '/NORESTART', '/SP-',
        "/DIR=`"$directory`"", "/LOG=`"$root\install.log`""
    ) -WindowStyle Hidden -PassThru -Wait
    if ($process.ExitCode -ne 0) { throw "Installer exited with code $($process.ExitCode). Logs: $root" }
    Assert-ProtocolRegistration (Join-Path $directory 'RCP UI.exe')
} finally {
    $uninstaller = Join-Path $directory 'unins000.exe'
    if (Test-Path -LiteralPath $uninstaller) {
        $process = Start-Process -FilePath $uninstaller -ArgumentList @(
            '/VERYSILENT', '/SUPPRESSMSGBOXES', '/NORESTART', "/LOG=`"$root\uninstall.log`""
        ) -WindowStyle Hidden -PassThru -Wait
        if ($process.ExitCode -ne 0) { throw "Uninstaller exited with code $($process.ExitCode). Logs: $root" }
    }
}
if (Test-Path -LiteralPath $protocol) { throw 'Uninstall left the rcp-ui:// protocol registered.' }
if (Test-Path -LiteralPath $uninstallKey) { throw 'Uninstall left the application registered.' }
Write-Output "Verified uninstall removes the protocol registration. Logs: $root"
