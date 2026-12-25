# Signs an executable on a fresh Windows Actions runner, when the repository
# has a certificate.
param([Parameter(Mandatory)][string]$File)

$ErrorActionPreference = 'Stop'
if (!$env:WINDOWS_PFX_BASE64 -and !$env:WINDOWS_PFX_PASSWORD) {
    Write-Warning 'No Windows certificate configured. The executable stays unsigned.'
    exit 0
}
if (!$env:WINDOWS_PFX_BASE64 -or !$env:WINDOWS_PFX_PASSWORD) {
    throw 'Set both WINDOWS_PFX_BASE64 and WINDOWS_PFX_PASSWORD for signing.'
}
$tool = Get-ChildItem "${env:ProgramFiles(x86)}\Windows Kits\10\bin\*\x64\signtool.exe" |
    Sort-Object FullName -Descending | Select-Object -First 1
if (!$tool) { throw 'Could not locate signtool.exe in the Windows SDK.' }

$pfx = Join-Path $env:RUNNER_TEMP 'wideshift.pfx'
try {
    $password = ConvertTo-SecureString -String $env:WINDOWS_PFX_PASSWORD -AsPlainText -Force
    [IO.File]::WriteAllBytes($pfx, [Convert]::FromBase64String($env:WINDOWS_PFX_BASE64))
    $cert = @(Import-PfxCertificate -FilePath $pfx -CertStoreLocation Cert:\CurrentUser\My -Password $password |
        Where-Object HasPrivateKey)
    if ($cert.Count -ne 1) { throw 'Expected one signing identity in the PFX.' }
} finally {
    Remove-Item -LiteralPath $pfx -ErrorAction SilentlyContinue
}

& $tool.FullName sign /sha1 $cert[0].Thumbprint /fd SHA256 /tr http://timestamp.digicert.com /td SHA256 $File
if ($LASTEXITCODE -ne 0) { throw "Could not sign $File." }
& $tool.FullName verify /pa $File
if ($LASTEXITCODE -ne 0) { throw "Signature verification failed for $File." }
