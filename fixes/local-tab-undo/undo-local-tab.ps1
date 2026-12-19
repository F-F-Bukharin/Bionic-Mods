# Undoes ONLY the Basalt "Local tab" edit in Bionic's renderer\main_window.js, in place.
# It swaps one exact piece of text back and leaves everything else in the file alone (the later Shell Approval
# Reviewer fix stays). If the text isn't there exactly once (Bionic was updated, or the edit is already undone),
# it changes nothing and says so. The old file is saved next to it first.
#
# Close Bionic first (tray icon too), then:  powershell -File undo-local-tab.ps1
# Add -WhatIf to only report what it would do.
param([switch]$WhatIf)

$ErrorActionPreference = 'Stop'
$file = 'C:\Users\Huntress\AppData\Local\Programs\Bionic\resources\app\.webpack-bionic\renderer\main_window.js'

# the Local-tab filter as the edit left it, and as Bionic ships it (found by diffing main_window.js.orig against
# main_window.js.basalt-local-patched: the only difference, same length)
$patched  = '"local"===n?"indexed"===e.modelKind||"lmLink"===e.modelKind||"externalApi"===e.modelKind:"cloud"===e.modelKind||"chatGPTPlan"===e.modelKind'
$original = '"local"===n?"indexed"===e.modelKind||"lmLink"===e.modelKind:"cloud"===e.modelKind||"externalApi"===e.modelKind||"chatGPTPlan"===e.modelKind'

if (-not (Test-Path -LiteralPath $file)) { throw "not found: $file" }
if (Get-Process -Name 'Bionic' -ErrorAction SilentlyContinue) {
    Write-Warning 'Bionic is running: close it fully (tray icon too) so it loads the restored file. Continuing anyway.'
}

# Latin-1 maps every byte to one char and back, so the rest of the file is written back byte for byte
$enc  = [Text.Encoding]::GetEncoding(28591)
$text = $enc.GetString([IO.File]::ReadAllBytes($file))

$nPatched  = [regex]::Matches($text, [regex]::Escape($patched)).Count
$nOriginal = [regex]::Matches($text, [regex]::Escape($original)).Count
if ($nPatched -eq 0 -and $nOriginal -eq 1) { Write-Host 'Already undone: the Local tab filter is Bionic''s own. Nothing changed.'; return }
if ($nPatched -ne 1) { throw "expected the edited filter exactly once, found $nPatched (Bionic updated?). Nothing changed." }

if ($WhatIf) { Write-Host 'Would restore the Local tab filter (1 match). Nothing changed.'; return }

$bak = "$file.before-undo-local-tab-$(Get-Date -Format yyyyMMdd-HHmmss)"
Copy-Item -LiteralPath $file -Destination $bak
$i = $text.IndexOf($patched, [StringComparison]::Ordinal)
$new = $text.Substring(0, $i) + $original + $text.Substring($i + $patched.Length)
[IO.File]::WriteAllBytes($file, $enc.GetBytes($new))
Write-Host "Local tab edit undone. Old file kept as $bak"
