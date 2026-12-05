<#
.SYNOPSIS
  Dessine les images de l'installeur Windows (NSIS) à partir de l'icône de l'application : bandeau 150x57 et panneau latéral 164x314.

.DESCRIPTION
  Écrit src-tauri/nsis/header.bmp et sidebar.bmp (BMP 24 bits, format imposé par NSIS), référencés dans
  src-tauri/tauri.conf.json (bundle.windows.nsis). À relancer si l'icône ou la charte change :
    powershell -File scripts/images-installeur.ps1
  -Apercu <dossier> : écrit aussi des aperçus PNG.
#>
param([string]$Apercu = "")
$ErrorActionPreference = "Stop"
Add-Type -AssemblyName System.Drawing
Set-Location (Split-Path $PSScriptRoot -Parent)
$dossier = "src-tauri/nsis"
New-Item -ItemType Directory -Force $dossier | Out-Null
$logo = [System.Drawing.Image]::FromFile((Resolve-Path "src-tauri/icons/128x128@2x.png").Path)

function Couleur([string]$hex) { [System.Drawing.ColorTranslator]::FromHtml($hex) }
function Nouvelle-Image([int]$l, [int]$h) {
  $b = New-Object System.Drawing.Bitmap($l, $h, [System.Drawing.Imaging.PixelFormat]::Format24bppRgb)
  $g = [System.Drawing.Graphics]::FromImage($b)
  $g.SmoothingMode = "AntiAlias"; $g.TextRenderingHint = "AntiAliasGridFit"; $g.InterpolationMode = "HighQualityBicubic"
  return @($b, $g)
}
function Enregistrer($b, [string]$nom) {
  $b.Save((Join-Path (Get-Location) "$dossier/$nom.bmp"), [System.Drawing.Imaging.ImageFormat]::Bmp)
  if ($Apercu) { $b.Save((Join-Path $Apercu "$nom.png"), [System.Drawing.Imaging.ImageFormat]::Png) }
}

# --- Panneau latéral : dégradé corail très clair, logo, nom et accroche ---
$b, $g = Nouvelle-Image 164 314
$degrade = New-Object System.Drawing.Drawing2D.LinearGradientBrush((New-Object System.Drawing.Rectangle 0, 0, 164, 314), (Couleur "#fffaf8"), (Couleur "#fde3dc"), 90)
$g.FillRectangle($degrade, 0, 0, 164, 314)
$g.DrawImage($logo, 34, 66, 96, 96)
$texte = New-Object System.Drawing.SolidBrush (Couleur "#1b2433")
$doux = New-Object System.Drawing.SolidBrush (Couleur "#5b6678")
$centre = New-Object System.Drawing.StringFormat; $centre.Alignment = "Center"
$titre = New-Object System.Drawing.Font("Segoe UI Semibold", 22, [System.Drawing.FontStyle]::Regular, [System.Drawing.GraphicsUnit]::Pixel)
$sans = New-Object System.Drawing.Font("Segoe UI", 12, [System.Drawing.FontStyle]::Regular, [System.Drawing.GraphicsUnit]::Pixel)
$g.DrawString("MailBridge", $titre, $texte, (New-Object System.Drawing.RectangleF 0, 176, 164, 34), $centre)
$g.DrawString("Vos logiciels envoient,`nMailBridge livre.", $sans, $doux, (New-Object System.Drawing.RectangleF 0, 214, 164, 44), $centre)
$g.Dispose(); Enregistrer $b "sidebar"

# --- Bandeau : fond blanc, logo à droite (l'assistant écrit le titre à gauche) ---
$b, $g = Nouvelle-Image 150 57
$g.Clear((Couleur "#ffffff"))
$g.DrawImage($logo, 98, 8, 41, 41)
$g.Dispose(); Enregistrer $b "header"

$logo.Dispose()
Write-Host "Images ecrites dans $dossier (header.bmp 150x57, sidebar.bmp 164x314)."
