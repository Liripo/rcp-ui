$ErrorActionPreference = 'Stop'
Push-Location (Join-Path $PSScriptRoot '..')
try {
    $version = (Get-Content nsh.json -Raw | ConvertFrom-Json).version
    nsh package --target windows --out dist
    if ($LASTEXITCODE -ne 0) { throw 'nsh package failed' }
    $licenses = New-Item -ItemType Directory -Force -Path 'dist/RCP UI/ThirdParty'
    Copy-Item -Path 'src/ui/vendor/LICENSE','src/ui/vendor/LICENSE-APACHE','src/ui/vendor/NOTICE' -Destination $licenses.FullName
    $iscc = (Get-Command 'ISCC.exe' -ErrorAction SilentlyContinue).Source
    if (!$iscc) { $iscc = "${env:ProgramFiles(x86)}\Inno Setup 6\ISCC.exe" }
    $out = (Resolve-Path dist).Path
    & $iscc '/Q' "/O$out" 'dist/RCP UI.iss'
    if ($LASTEXITCODE -ne 0) { throw 'Inno Setup failed' }
    $setup = Get-Item -LiteralPath 'dist/RCP UI-setup.exe'
    Copy-Item -LiteralPath $setup.FullName -Destination "dist/rcp-ui-$version-windows-x64-setup.exe"
} finally {
    Pop-Location
}
