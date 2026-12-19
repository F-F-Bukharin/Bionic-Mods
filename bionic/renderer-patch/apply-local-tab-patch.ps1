<#
.SYNOPSIS
  Bionic renderer patch: lists "external API" models (Basalt, "Qwen 4 Optimal-B") under the Local tab of the model picker.

.DESCRIPTION
  The patch is one in-place replacement of 36 bytes in main_window.js (same file size, offset 2,460,956 in Bionic 1.2.6+2):
  the condition  "externalApi"===e.modelKind  moves from the cloud list to the local list. See local-tab.diff.txt.

  Safe by construction:
   * refuses while Bionic.exe is running (close it fully, tray included);
   * checks the file's SHA-256: the known stock 1.2.6+2 file is patched, an already patched file is left alone, any other
     file (a different Bionic version) is patched only if the exact search string occurs exactly ONCE (and says so);
   * backs the file up next to itself as main_window.js.orig-<timestamp> first, and -Undo puts it back;
   * -WhatIf shows what would happen and writes nothing.
  A Bionic update replaces main_window.js and silently drops the patch: run this again after updating.

  Pack default: it is NOT applied by install.ps1. Run it yourself when Bionic is closed.
#>
[CmdletBinding(SupportsShouldProcess = $true)]
param(
  [string]$Renderer = (Join-Path $env:LOCALAPPDATA 'Programs\Bionic\resources\app\.webpack-bionic\renderer\main_window.js'),
  [switch]$Undo
)
$ErrorActionPreference = 'Stop'

$stockSha   = '1E2492AA1FC9706FA30EA781F01820B539FBD8D334D96DDF8E9477975E5AB7EE'   # Bionic 1.2.6+2 main_window.js
$patchedSha = '09E5BE2B6B5A997376351C953E46EF06358AD5878220491D59E7DD5CC0E899EA'
$find    = '"local"===n?"indexed"===e.modelKind||"lmLink"===e.modelKind:"cloud"===e.modelKind||"externalApi"===e.modelKind||"chatGPTPlan"===e.modelKind'
$replace = '"local"===n?"indexed"===e.modelKind||"lmLink"===e.modelKind||"externalApi"===e.modelKind:"cloud"===e.modelKind||"chatGPTPlan"===e.modelKind'

if (-not (Test-Path -LiteralPath $Renderer)) { Write-Host "Not found: $Renderer" -ForegroundColor Red; exit 1 }
$explicit = $PSBoundParameters.ContainsKey('Renderer')
if (-not $explicit -and @(Get-Process -Name 'Bionic' -ErrorAction SilentlyContinue).Count -gt 0) {
  Write-Host 'Bionic.exe is running. Quit it completely (tray icon too), then run this again.' -ForegroundColor Red; exit 3
}

if ($Undo) {
  $baks = @(Get-ChildItem -LiteralPath (Split-Path -Parent $Renderer) -Filter 'main_window.js.orig-*' | Sort-Object LastWriteTime -Descending)
  if ($baks.Count -eq 0) { Write-Host 'No main_window.js.orig-* backup next to the file: nothing to undo.' -ForegroundColor Red; exit 1 }
  if ($PSCmdlet.ShouldProcess($Renderer, "restore $($baks[0].Name)")) { Copy-Item -LiteralPath $baks[0].FullName -Destination $Renderer -Force; Write-Host "Restored from $($baks[0].Name)" }
  exit 0
}

# .NET hashing on purpose: under -WhatIf, Get-FileHash returns nothing
function Get-Sha256Upper([string]$p) {
  $h = [System.Security.Cryptography.SHA256]::Create()
  $fs = [System.IO.File]::OpenRead($p)
  try { return ([System.BitConverter]::ToString($h.ComputeHash($fs))).Replace('-', '') } finally { $fs.Dispose(); $h.Dispose() }
}
$sha = Get-Sha256Upper $Renderer
if ($sha -eq $patchedSha) { Write-Host 'Already patched (SHA-256 matches the patched file). Nothing to do.'; exit 0 }
if ($sha -eq $stockSha) { Write-Host 'Stock Bionic 1.2.6+2 file recognised.' }
else { Write-Host "Unknown main_window.js (SHA-256 $sha): a different Bionic version. Trying the exact string replacement anyway." -ForegroundColor Yellow }

# Latin-1 maps every byte to one char, so the 8.5 MB bundle round-trips byte for byte
$bytes = [System.IO.File]::ReadAllBytes($Renderer)
$text = [System.Text.Encoding]::GetEncoding(28591).GetString($bytes)
$first = $text.IndexOf($find, [System.StringComparison]::Ordinal)
if ($first -lt 0) { Write-Host 'The search string is not in this file: the Bionic build changed. Patch NOT applied.' -ForegroundColor Red; exit 4 }
$second = $text.IndexOf($find, $first + 1, [System.StringComparison]::Ordinal)
if ($second -ge 0) { Write-Host 'The search string occurs more than once: ambiguous. Patch NOT applied.' -ForegroundColor Red; exit 4 }
Write-Host "Replacement at offset $first ($($find.Length) bytes, same length: $($find.Length -eq $replace.Length))."

$new = $text.Substring(0, $first) + $replace + $text.Substring($first + $find.Length)
if ($PSCmdlet.ShouldProcess($Renderer, 'patch (backup main_window.js.orig-<timestamp> first)')) {
  $bak = $Renderer + '.orig-' + (Get-Date -Format 'yyyyMMdd-HHmmss')
  Copy-Item -LiteralPath $Renderer -Destination $bak
  [System.IO.File]::WriteAllBytes($Renderer, [System.Text.Encoding]::GetEncoding(28591).GetBytes($new))
  $after = Get-Sha256Upper $Renderer
  Write-Host "Patched. Backup: $bak"
  if ($sha -eq $stockSha -and $after -ne $patchedSha) { Write-Host "WARNING: result hash $after differs from the known patched hash; restoring the backup." -ForegroundColor Red; Copy-Item -LiteralPath $bak -Destination $Renderer -Force; exit 5 }
  Write-Host 'Start Bionic and press Ctrl+R once. Undo: apply-local-tab-patch.ps1 -Undo'
}
