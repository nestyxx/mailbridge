# Signature de code de l'exécutable et de l'installeur (appelé par Tauri via bundle.windows.signCommand : un seul argument,
# le fichier à signer). Même mécanisme que les autres applications Arobase : Azure Artifact Signing via signtool et la
# bibliothèque cliente de Microsoft. Sans configuration de signature (poste d'un contributeur, GitHub Actions), le fichier reste
# non signé et la compilation continue.
#
# Configuration, hors du dépôt (les dossiers se changent avec AROBASE_SECRETS_DIR / AROBASE_SIGNING_CLIENT_DIR, que renseigne
# le script de publication) :
#   <secrets>/azure-signing.json  {"endpoint": "...", "account": "...", "profile": "..."}
#   <secrets>/azure-signing.env   AZURE_TENANT_ID=..., AZURE_CLIENT_ID=..., AZURE_CLIENT_SECRET=...  (un par ligne)
param([string]$Fichier)

$secrets = if ($env:AROBASE_SECRETS_DIR) { $env:AROBASE_SECRETS_DIR } else { Join-Path $env:USERPROFILE ".arobase-signing\secrets" }
$client = if ($env:AROBASE_SIGNING_CLIENT_DIR) { $env:AROBASE_SIGNING_CLIENT_DIR } else { Join-Path $env:USERPROFILE ".arobase-signing\client" }
$azure = Join-Path $secrets "azure-signing.json"

if (-not (Test-Path $azure)) {
    Write-Host "signer.ps1 : aucune configuration de signature, fichier laisse non signe ($Fichier)"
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
if (-not (Test-Path $dlib)) { Write-Error "bibliotheque cliente de signature introuvable : $dlib"; exit 1 }
if (-not $signtool) { Write-Error "signtool.exe introuvable (Windows SDK)"; exit 1 }

$meta = Join-Path $env:TEMP "mailbridge-signing-metadata.json"
@{ Endpoint = $c.endpoint; CodeSigningAccountName = $c.account; CertificateProfileName = $c.profile } | ConvertTo-Json | Set-Content $meta -Encoding ascii
# Le service de signature ou le serveur d'horodatage échoue parfois une fois (une compilation signe plusieurs fichiers) : 4 essais au plus.
$code = 1
foreach ($essai in 1..4) {
    & $signtool.FullName sign /v /fd SHA256 /tr http://timestamp.acs.microsoft.com /td SHA256 /d "MailBridge" /dlib (Resolve-Path $dlib).Path /dmdf $meta $Fichier
    $code = $LASTEXITCODE
    if ($code -eq 0) { break }
    Write-Host "signature : essai $essai en echec (code $code), nouvel essai dans 5 s"
    Start-Sleep -Seconds 5
}
Remove-Item $meta -ErrorAction SilentlyContinue
exit $code
