# apply.ps1 - Qwen 4 Optimal-B: system prompt + Library listing for Bionic.  (ASCII only, Windows PowerShell 5.1)
#
#   powershell -NoProfile -ExecutionPolicy Bypass -File "C:\Users\Huntress\.lmstudio\archive\optimal-b-prompt-2026-12-19\apply.ps1"
#
# What it does (idempotent: running it again changes nothing that is already in place):
#  1. PROMPT  Bionic has no per-model system prompt for External API models (external-api-models.json is a strict
#     schema, and user-concrete-model-default-config is keyed by indexed local models). So:
#       - main\app.js gets two small edits: a helper __kxSP() and one call in the External API request path. The helper
#         appends "\n" + <text from external-api-system-prompts.json for this model's name> to the system prompt, the
#         same rule Bionic uses for local models. Missing file / bad JSON / other model = request unchanged.
#       - external-api-system-prompts.json (next to external-api-models.json) is written with the EXACT string of
#         llm.prediction.systemPrompt from hub\models\local\qwen-4-optimal\model.yaml (raw JSON token copied
#         verbatim), after checking in code that the yaml string == qwen-4-optimal-system-prompt.md.
#       - the stored string is then compared with the yaml string in PowerShell AND in Node (verify-prompt.js).
#     external-api-models.json is NOT touched.
#  2. LIBRARY  Bionic's Mods\library-external.js (a mod: rows for the enabled External API models under My Models).
#     Needs only Ctrl+R in Bionic, no restart.
#
# Switches:
#   -Check          dry run: all checks + previews written under work\ only; touches nothing of Bionic's. Safe while Bionic runs.
#   -Verify         read-only post-check of what is installed. Safe while Bionic runs.
#   -SkipPrompt     only the Library mod (allowed while Bionic runs; use it to refresh the mod's data).
#   -SkipLibrary    only the prompt part.
#   -AcceptNewYaml  the yaml prompt changed since it was approved: use the current text.
#   -NoNodeCheck    skip node --check / the Node comparison when node.exe is missing.
# The prompt part refuses to run while Bionic.exe is running (it replaces main\app.js).
[CmdletBinding()]
param(
  [switch]$Check,
  [switch]$Verify,
  [switch]$SkipPrompt,
  [switch]$SkipLibrary,
  [switch]$AcceptNewYaml,
  [switch]$NoNodeCheck
)
$ErrorActionPreference = 'Stop'
. (Join-Path $PSScriptRoot 'common.ps1')

$script:problems = 0
function Fail([string]$m) { Bad $m; $script:problems++ }

# ------------------------------------------------------------------ app.js
function Get-AppJsPlan {
  if (-not (Test-Path -LiteralPath $AppJs)) { throw "app.js not found: $AppJs" }
  $bytes = [System.IO.File]::ReadAllBytes($AppJs)
  $sha = Get-Sha256 $bytes
  Info "app.js: $($bytes.Length) bytes, sha256 $sha"
  if ($sha -ne $AppJsPreparedSha) { Warn "app.js is not byte-identical to the one this was prepared against ($($AppJsPreparedSha.Substring(0,12))...). Fine when another patch changed it; the anchors decide." }
  $enc = Get-Latin1
  $t = $enc.GetString($bytes)
  if ($t.Contains('function __kxSP(')) {
    $c1 = Get-Occurrences $t $A1New; $c2 = Get-Occurrences $t $A2New
    if ($c1 -eq 1 -and $c2 -eq 1) { return [pscustomobject]@{ State = 'patched'; Bytes = $bytes; Sha = $sha; Text = $t; NewBytes = $null } }
    throw 'app.js contains a __kxSP helper but not exactly our two edits (partial or foreign patch). Run undo.ps1, or inspect by hand. Nothing written.'
  }
  $c1 = Get-Occurrences $t $A1Old; $c2 = Get-Occurrences $t $A2Old
  if ($c1 -ne 1 -or $c2 -ne 1) { throw "anchor text not found exactly once in app.js (found $c1 and $c2, need 1 and 1). Bionic was probably updated; the patch needs redoing. Nothing written." }
  $new = $t.Replace($A1Old, $A1New).Replace($A2Old, $A2New)
  $nb = $enc.GetBytes($new)
  $delta = ($A1New.Length - $A1Old.Length) + ($A2New.Length - $A2Old.Length)
  if (($nb.Length - $bytes.Length) -ne $delta) { throw "size delta is $($nb.Length - $bytes.Length), expected $delta. Nothing written." }
  # undoing our two edits on the result must give back the original bytes exactly
  $back = $new.Replace($A1New, $A1Old).Replace($A2New, $A2Old)
  if (-not (Test-Same $back $t)) { throw 'reverse edit does not reproduce the original app.js. Nothing written.' }
  $nsha = Get-Sha256 $nb
  if ($sha -eq $AppJsPreparedSha -and $nsha -ne $AppJsPatchedSha) { throw "patched sha256 $nsha differs from the one Node computed when preparing ($AppJsPatchedSha). Nothing written." }
  Info "patched app.js would be $($nb.Length) bytes (+$delta), sha256 $nsha"
  return [pscustomobject]@{ State = 'unpatched'; Bytes = $bytes; Sha = $sha; Text = $t; NewBytes = $nb; NewSha = $nsha }
}

function Invoke-PromptPart([bool]$Dry) {
  Info '--- PROMPT ---'
  $y = Assert-PromptSources $AcceptNewYaml.IsPresent
  $plan = Get-AppJsPlan
  New-Item -ItemType Directory -Force -Path $Work | Out-Null

  # sidecar text (always built, previewed under work\)
  $sidecarText = New-SidecarText $y.Raw
  $preview = Join-Path $Work 'external-api-system-prompts.preview.json'
  [System.IO.File]::WriteAllText($preview, $sidecarText, (New-Utf8))
  $stored = Read-SidecarPrompt $preview
  if (-not (Test-Same $stored $y.Text)) { throw 'PREVIEW sidecar string differs from the yaml string. Nothing written.' }
  Ok 'preview sidecar: stored string == yaml string (PowerShell, ordinal)'
  $code = Invoke-Node @($VerifyJs, $Yaml, $preview, $ModelName, $PromptMd) 'verify-preview'
  if ($code -eq 0) { Ok 'preview sidecar: Node agrees (yaml, sidecar and md identical)' }
  elseif ($code -eq -1) { if ($NoNodeCheck) { Warn 'node missing: Node comparison skipped' } else { throw 'node.exe not found for the Node comparison (use -NoNodeCheck to skip). Nothing written.' } }
  else { throw 'Node comparison of preview sidecar FAILED. Nothing written.' }

  if ($plan.State -eq 'unpatched') {
    $tmp = Join-Path $Work 'app.patched.js'
    [System.IO.File]::WriteAllBytes($tmp, $plan.NewBytes)
    Test-NodeSyntax $tmp
  } else { Ok 'app.js already carries both edits' }

  if ($Dry) { Info 'dry run: app.js and the sidecar were NOT written'; return }

  if (Test-BionicRunning) { throw 'Bionic.exe is running. Close Bionic (all windows, tray icon too) and run this again. Nothing written.' }
  New-Item -ItemType Directory -Force -Path $Backup | Out-Null

  if ($plan.State -eq 'unpatched') {
    $bk = Join-Path $Backup 'app.js.pre-optimal-b'
    if (Test-Path -LiteralPath $bk) { Move-Item -LiteralPath $bk -Destination ($bk + '.' + (Get-Date -Format 'yyyyMMdd-HHmmss')) }
    Copy-Item -LiteralPath $AppJs -Destination $bk
    if ((Get-Sha256 ([System.IO.File]::ReadAllBytes($bk))) -ne $plan.Sha) { throw 'backup of app.js does not match the original; app.js untouched.' }
    Ok "backup: $bk"
    [System.IO.File]::WriteAllBytes($AppJs, $plan.NewBytes)
    if ((Get-Sha256 ([System.IO.File]::ReadAllBytes($AppJs))) -ne $plan.NewSha) {
      Copy-Item -LiteralPath $bk -Destination $AppJs -Force
      throw 'written app.js does not match the expected hash; the backup was copied back.'
    }
    Ok 'app.js patched (two edits) and re-read: hash matches'
  }

  if (Test-Path -LiteralPath $Sidecar) {
    $cur = [System.IO.File]::ReadAllText($Sidecar, (New-Utf8)) | ConvertFrom-Json
    $others = @($cur.PSObject.Properties | Where-Object { $_.Name -ne $ModelName })
    if ($others.Count -gt 0) { throw "$Sidecar already has other entries; merge by hand (nothing written for the sidecar)." }
    Copy-Item -LiteralPath $Sidecar -Destination (Join-Path $Backup 'external-api-system-prompts.json.before') -Force
  }
  [System.IO.File]::WriteAllText($Sidecar, $sidecarText, (New-Utf8))
  Ok "sidecar written: $Sidecar"
}

# ------------------------------------------------------------------ Library mod
function Get-ModText {
  if (-not (Test-Path -LiteralPath $ModTemplate)) { throw "mod template not found: $ModTemplate" }
  if (-not (Test-Path -LiteralPath $ExtJson)) { throw "external-api-models.json not found: $ExtJson" }
  $tpl = [System.IO.File]::ReadAllText($ModTemplate, (New-Utf8))
  if (-not ($tpl.Contains('/*__DATA__*/[]') -and $tpl.Contains("/*__CFG__*/''"))) { throw 'template placeholders missing' }
  $j = [System.IO.File]::ReadAllText($ExtJson, (New-Utf8)) | ConvertFrom-Json
  $slots = $null
  if (Test-Path -LiteralPath $BasaltStart) {
    $mm = [regex]::Match([System.IO.File]::ReadAllText($BasaltStart, (New-Utf8)), 'Slots \(--max-running\), default (\d+)')
    if ($mm.Success) { $slots = [int]$mm.Groups[1].Value }
    $envSlots = [Environment]::GetEnvironmentVariable('KIT_BASALT_SLOTS', 'User')
    if ($envSlots -match '^\d+$') { $slots = [int]$envSlots }
  }
  $list = New-Object System.Collections.ArrayList
  foreach ($p in $j.models.PSObject.Properties) {
    $e = $p.Value
    if ($e.enabled -ne $true) { continue }
    $engine = $null; $s = $null
    if ([string]$e.comments -match 'Basalt') { $engine = 'Basalt'; $s = $slots }
    $levels = @(); if ($null -ne $e.reasoningLevels) { $levels = @($e.reasoningLevels | ForEach-Object { [string]$_ }) }
    $base = [string]$e.baseUrl -replace '^(https?://)[^/@]*@', '$1'
    # only these fields; never apiKey
    [void]$list.Add([ordered]@{
      name = [string]$p.Name; model = [string]$e.model; baseUrl = $base; apiStyle = [string]$e.apiStyle
      maxContextLength = [int]$e.maxContextLength; maxOutputTokens = [int]$e.maxOutputTokens
      vision = [bool]$e.vision; reasoningLevels = $levels; engine = $engine; slots = $s
    })
  }
  $data = ConvertTo-Json -InputObject @($list.ToArray()) -Depth 4 -Compress
  if ($list.Count -eq 0) { $data = '[]' }
  $cfg = ConvertTo-Json -InputObject $ExtJson -Compress
  Info "mod data: $($list.Count) enabled External API model(s): $((@($list | ForEach-Object { $_.name })) -join ', ')"
  return $tpl.Replace('/*__DATA__*/[]', $data).Replace("/*__CFG__*/''", $cfg)
}

function Invoke-LibraryPart([bool]$Dry) {
  Info '--- LIBRARY MOD ---'
  $text = Get-ModText
  New-Item -ItemType Directory -Force -Path $Work | Out-Null
  $prev = Join-Path $Work 'library-external.preview.js'
  [System.IO.File]::WriteAllText($prev, $text, (New-Utf8))
  if ($text -match 'apiKey') { throw 'generated mod mentions apiKey; refusing.' }
  Test-NodeSyntax $prev
  if ($Dry) { Info 'dry run: the mod was NOT installed'; return }
  if (-not (Test-Path -LiteralPath $ModsDir)) { throw "Mods folder not found: $ModsDir" }
  New-Item -ItemType Directory -Force -Path $Backup | Out-Null
  if (Test-Path -LiteralPath $ModDest) { Copy-Item -LiteralPath $ModDest -Destination (Join-Path $Backup 'library-external.js.before') -Force }
  [System.IO.File]::WriteAllText($ModDest, $text, (New-Utf8))
  Ok "mod installed: $ModDest  (press Ctrl+R in Bionic; kit lists it in _index.js on window load)"
}

# ------------------------------------------------------------------ verify
function Invoke-VerifyAll {
  Info '--- VERIFY (read-only) ---'
  $y = Get-YamlPrompt; $md = Get-MdPrompt
  if (Test-Same $y.Text $md) { Ok 'yaml string == .md file (ordinal)' } else { Fail 'yaml string != .md file' }
  if ((Get-Sha256Text $y.Text) -eq $PromptSha) { Ok 'yaml prompt matches the approved sha256' } else { Warn 'yaml prompt differs from the approved sha256 (changed since prepared)' }
  $stored = Read-SidecarPrompt $Sidecar
  if ($null -eq $stored) { Fail "no entry '$ModelName' in $Sidecar" }
  elseif (Test-Same $stored $y.Text) { Ok "sidecar string == yaml string ($($stored.Length) chars, sha256 $(Get-Sha256Text $stored))" }
  else { Fail 'sidecar string != yaml string' }
  if (Test-Path -LiteralPath $Sidecar) {
    $code = Invoke-Node @($VerifyJs, $Yaml, $Sidecar, $ModelName, $PromptMd) 'verify-live'
    if ($code -eq 0) { Ok 'Node agrees: yaml, sidecar and md identical' } elseif ($code -eq -1) { Warn 'node missing: Node comparison skipped' } else { Fail 'Node comparison failed' }
  }
  $t = (Get-Latin1).GetString([System.IO.File]::ReadAllBytes($AppJs))
  if ((Get-Occurrences $t $A1New) -eq 1 -and (Get-Occurrences $t $A2New) -eq 1) { Ok 'app.js carries both edits' } else { Fail 'app.js does not carry both edits (not applied, or Bionic/another patch replaced it)' }
  if (Test-Path -LiteralPath $ModDest) { Ok "mod present: $ModDest" } else { Warn 'Library mod not installed' }
  if (Test-BionicRunning) { Info 'Bionic.exe is running (edits to app.js load at the next start)' } else { Info 'Bionic.exe is not running' }
  Info "In Bionic: pick Qwen 4 Optimal-B, new chat, ask 'quote the first line of your system prompt' -> '# Qwen 4 Optimal - System Prompt' (em dash)."
}

# ------------------------------------------------------------------ main
try {
  if ($Verify) { Invoke-VerifyAll; if ($script:problems -gt 0) { exit 1 } else { exit 0 } }
  if ($Check) { Info 'CHECK mode: nothing of Bionic is written' }
  if (-not $SkipPrompt) { Invoke-PromptPart $Check.IsPresent }
  if (-not $SkipLibrary) { Invoke-LibraryPart $Check.IsPresent }
  if (-not $Check) {
    Info 'Final verification:'
    Invoke-VerifyAll
    if ($script:problems -gt 0) { throw "$($script:problems) verification problem(s)" }
    Ok 'DONE. Start Bionic. Undo: undo.ps1 (same folder).'
  } else { Ok 'CHECK finished: all preconditions hold' }
  exit 0
} catch {
  Bad $_.Exception.Message
  exit 1
}
