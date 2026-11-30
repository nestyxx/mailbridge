# Code signing of the executable and the installer (called by Tauri through bundle.windows.signCommand: one argument,
# the file to sign). Same mechanism as the other Arobase apps: Azure Artifact Signing through signtool and Microsoft's
# client library. Without the signing configuration (a contributor's machine, GitHub Actions) the file is left unsigned
# and the build goes on.
#
# Configuration, outside the repository (override the folders with AROBASE_SECRETS_DIR / AROBASE_SIGNING_CLIENT_DIR):
#   <secrets>/azure-signing.json  {"endpoint": "...", "account": "...", "profile": "..."}
#   <secrets>/azure-signing.env   AZURE_TENANT_ID=..., AZURE_CLIENT_ID=..., AZURE_CLIENT_SECRET=...  (one per line)
param([string]$Fichier)

$secrets = if ($env:AROBASE_SECRETS_DIR) { $env:AROBASE_SECRETS_DIR } else { Join-Path $PSScriptRoot "..\..\signing-host\_secrets" }
$client = if ($env:AROBASE_SIGNING_CLIENT_DIR) { $env:AROBASE_SIGNING_CLIENT_DIR } else { Join-Path $PSScriptRoot "..\..\signing-host\_deploy\azure-signing-client" }
$azure = Join-Path $secrets "azure-signing.json"

if (-not (Test-Path $azure)) {
    Write-Host "signer.ps1: no signing configuration, file left unsigned ($Fichier)"
    exit 0
}

$envAzure = Join-Path $secrets "azure-signing.env"
if (Test-Path $envAzure) {
    foreach ($ligne in Get-Content $envAzure) {
        if ($ligne -match '^\s*([A-Z_]+)\s*=\s*(.+?)\s*$') { Set-Item -Path "Env:$($Matches[1])" -Value $Matches[2] }
    }
}
$c = Get-Content $azure -Raw | ConvertFrom-Json
$dlib = Join-Path $client "Azure.CodeSigning.Dlib.dll"
$signtool = Get-ChildItem "${env:ProgramFiles(x86)}\Windows Kits\10\bin\*\x64\signtool.exe" -ErrorAction SilentlyContinue | Sort-Object FullName -Descending | Select-Object -First 1
if (-not (Test-Path $dlib)) { Write-Error "signing client library not found: $dlib"; exit 1 }
if (-not $signtool) { Write-Error "signtool.exe not found (Windows SDK)"; exit 1 }

$meta = Join-Path $env:TEMP "mailbridge-signing-metadata.json"
@{ Endpoint = $c.endpoint; CodeSigningAccountName = $c.account; CertificateProfileName = $c.profile } | ConvertTo-Json | Set-Content $meta -Encoding ascii
# The signing service or the timestamp server sometimes fails once (a build signs several files): up to 4 attempts.
$code = 1
foreach ($essai in 1..4) {
    & $signtool.FullName sign /v /fd SHA256 /tr http://timestamp.acs.microsoft.com /td SHA256 /d "MailBridge" /dlib (Resolve-Path $dlib).Path /dmdf $meta $Fichier
    $code = $LASTEXITCODE
    if ($code -eq 0) { break }
    Write-Host "signing: attempt $essai failed (code $code), retrying in 5 s"
    Start-Sleep -Seconds 5
}
Remove-Item $meta -ErrorAction SilentlyContinue
exit $code
