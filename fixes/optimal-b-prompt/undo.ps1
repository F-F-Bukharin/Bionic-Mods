# undo.ps1 - takes back what apply.ps1 did.  (ASCII only, Windows PowerShell 5.1)
#
#   powershell -NoProfile -ExecutionPolicy Bypass -File "C:\Users\Huntress\.lmstudio\archive\optimal-b-prompt-2026-12-19\undo.ps1"
#
#  - main\app.js: the two edits are reversed in place by exact text (so any other patch made to app.js since, such as
#    the reviewer fix, is kept). Refuses while Bionic.exe runs. The pre-apply copy stays in backup\app.js.pre-optimal-b
#    as a last resort (copy it over app.js only if the in-place undo cannot be done; it would drop later patches).
#  - external-api-system-prompts.json: moved to backup\ (Bionic then sends no extra prompt for Optimal-B).
#  - Mods\library-external.js: moved to backup\ (Ctrl+R in Bionic).
# external-api-models.json was never touched.
# Switches: -SkipPrompt (only remove the mod), -SkipLibrary (only the prompt part), -NoNodeCheck.
[CmdletBinding()]
param(
  [switch]$SkipPrompt,
  [switch]$SkipLibrary,
  [switch]$NoNodeCheck
)
$ErrorActionPreference = 'Stop'
. (Join-Path $PSScriptRoot 'common.ps1')

try {
  New-Item -ItemType Directory -Force -Path $Backup | Out-Null
  $stamp = Get-Date -Format 'yyyyMMdd-HHmmss'

  if (-not $SkipPrompt) {
    Info '--- PROMPT ---'
    $bytes = [System.IO.File]::ReadAllBytes($AppJs)
    $enc = Get-Latin1
    $t = $enc.GetString($bytes)
    $c1 = Get-Occurrences $t $A1New; $c2 = Get-Occurrences $t $A2New
    if ($c1 -eq 1 -and $c2 -eq 1) {
      if (Test-BionicRunning) { throw 'Bionic.exe is running. Close it and run undo.ps1 again. Nothing changed.' }
      $back = $t.Replace($A1New, $A1Old).Replace($A2New, $A2Old)
      if (Test-Same $back $t) { throw 'reverse edit changed nothing; stopping.' }
      if ($back.Contains('__kxSP')) { throw 'reverse edit left __kxSP behind; stopping, nothing written.' }
      $nb = $enc.GetBytes($back)
      New-Item -ItemType Directory -Force -Path $Work | Out-Null
      $tmp = Join-Path $Work 'app.unpatched.js'
      [System.IO.File]::WriteAllBytes($tmp, $nb)
      Test-NodeSyntax $tmp
      Copy-Item -LiteralPath $AppJs -Destination (Join-Path $Backup "app.js.before-undo-$stamp") -Force
      [System.IO.File]::WriteAllBytes($AppJs, $nb)
      if ((Get-Sha256 ([System.IO.File]::ReadAllBytes($AppJs))) -ne (Get-Sha256 $nb)) { throw 'app.js re-read does not match what was written' }
      Ok 'app.js: both edits reversed (copy of the patched file kept in backup\)'
    } elseif ($c1 -eq 0 -and $c2 -eq 0 -and -not $t.Contains('__kxSP')) {
      Ok 'app.js carries none of our edits; nothing to reverse'
    } else {
      throw "app.js carries a partial or changed form of our edits (found $c1 and $c2). Not touching it; compare with backup\app.js.pre-optimal-b by hand."
    }
    if (Test-Path -LiteralPath $Sidecar) {
      Move-Item -LiteralPath $Sidecar -Destination (Join-Path $Backup "external-api-system-prompts.json.removed-$stamp") -Force
      Ok 'sidecar moved to backup\'
    } else { Info 'no sidecar present' }
  }

  if (-not $SkipLibrary) {
    Info '--- LIBRARY MOD ---'
    if (Test-Path -LiteralPath $ModDest) {
      Move-Item -LiteralPath $ModDest -Destination (Join-Path $Backup "library-external.js.removed-$stamp") -Force
      Ok 'mod moved to backup\ (press Ctrl+R in Bionic)'
    } else { Info 'mod not installed' }
  }
  Ok 'UNDO done.'
  exit 0
} catch {
  Bad $_.Exception.Message
  exit 1
}
