# common.ps1 - shared by apply.ps1 and undo.ps1 (dot-sourced). ASCII only: Windows PowerShell 5.1 reads scripts as ANSI.
# Prepared 2026-12-19 for "Qwen 4 Optimal-B" (External API model, Basalt behind the kit gate on 127.0.0.1:8080).

$Here        = $PSScriptRoot
$Work        = Join-Path $Here 'work'
$Backup      = Join-Path $Here 'backup'

$Bundle      = 'C:\Users\Huntress\AppData\Local\Programs\Bionic\resources\app\.webpack-bionic'
$AppJs       = Join-Path $Bundle 'main\app.js'
$BionicData  = 'C:\Users\Huntress\.lmstudio\apps\bionic'
$ExtJson     = Join-Path $BionicData 'external-api-models.json'
$Sidecar     = Join-Path $BionicData 'external-api-system-prompts.json'
$ModsDir     = Join-Path $BionicData "Bionic's Mods"
$ModDest     = Join-Path $ModsDir 'library-external.js'
$ModTemplate = Join-Path $Here 'library-external.template.js'
$VerifyJs    = Join-Path $Here 'verify-prompt.js'
$Yaml        = 'C:\Users\Huntress\.lmstudio\hub\models\local\qwen-4-optimal\model.yaml'
$PromptMd    = 'C:\Users\Huntress\.lmstudio\atlas\prompts\qwen-4-optimal-system-prompt.md'
$BasaltStart = 'C:\Users\Huntress\.lmstudio\basalt\start-basalt.ps1'
$ModelName   = 'Qwen 4 Optimal-B'

# The approved prompt as it was when this was prepared (decoded string, UTF-8 bytes). If the yaml changes later,
# apply.ps1 stops unless you pass -AcceptNewYaml.
$PromptSha   = '01ae96cad5b2140d0e53ef477368bd909a37a335103586a3ca257823f60f931d'
$PromptChars = 10918

# app.js this was prepared against (informational: other patches, such as the reviewer fix, legitimately change it;
# the two anchors below and node --check decide whether it is safe) and the result Node computed for it.
$AppJsPreparedSha = 'e4f2cd4f36252fae7c7ac907e7c302ede3f3a8adca227ac4cb2003910d4404dc'
$AppJsPatchedSha  = 'ad2d73574690f2e1e5d4e5f03a186697ae790869172ce8ab14818b520fb5179f'

# --- the two edits in main\app.js (external API model request path), exact text ---
$A1Prefix = @'
'vision':_0x2bc403['z'][_0x427c83(0x8baa)]()};
'@
$A1Suffix = @'
function _0x2cf639({apiStyle:
'@
$A2Old = @'
const _0x5887ea=await _0x574647['buildRequest'](_0x30118a[_0x55ffd4(0x6fa9)]);
'@
$A2New = @'
const _0x5887ea=await _0x574647['buildRequest'](__kxSP(_0x2d0f9d,_0x1129c2,_0x30118a[_0x55ffd4(0x6fa9)]));
'@
# Reads <dir of external-api-models.json>\external-api-system-prompts.json and, for the model entry's name, appends
# "\n" + its text to the NG context's systemPrompt: the same rule Bionic uses for local models
# (base prompt + "\n" + the model's configured llm.prediction.systemPrompt). Any problem: context unchanged.
$Helper = @'
function __kxSP(m,n,c){try{const f=require("fs"),p=require("path"),t=JSON.parse(f.readFileSync(p.join(p.dirname(m.path),"external-api-system-prompts.json"),"utf8"))[n];return"string"==typeof t&&t.length>0?{...c,systemPrompt:(c.systemPrompt?c.systemPrompt+"\n":"")+t}:c}catch(e){return"ENOENT"!==e.code&&console.warn("external-api-system-prompts:",e.message),c}}
'@
$A1Old = $A1Prefix + $A1Suffix
$A1New = $A1Prefix + $Helper + $A1Suffix

# ---------------------------------------------------------------- helpers
function Info([string]$m) { Write-Host "[..] $m" }
function Ok([string]$m)   { Write-Host "[ok] $m" -ForegroundColor Green }
function Warn([string]$m) { Write-Host "[!!] $m" -ForegroundColor Yellow }
function Bad([string]$m)  { Write-Host "[XX] $m" -ForegroundColor Red }

function New-Utf8 { New-Object System.Text.UTF8Encoding($false) }
function Get-Latin1 { [System.Text.Encoding]::GetEncoding(28591) }

function Get-Sha256([byte[]]$bytes) {
  $h = [System.Security.Cryptography.SHA256]::Create()
  try { return ([BitConverter]::ToString($h.ComputeHash($bytes))).Replace('-', '').ToLowerInvariant() } finally { $h.Dispose() }
}
function Get-Sha256Text([string]$s) { Get-Sha256 ((New-Utf8).GetBytes($s)) }

function Test-Same([string]$a, [string]$b) { [string]::Equals($a, $b, [System.StringComparison]::Ordinal) }

function Get-Occurrences([string]$hay, [string]$needle) {
  $c = 0; $i = 0
  while (($i = $hay.IndexOf($needle, $i, [System.StringComparison]::Ordinal)) -ge 0) { $c++; $i += $needle.Length }
  return $c
}

function Test-BionicRunning { return (@(Get-Process -Name 'Bionic' -ErrorAction SilentlyContinue).Count -gt 0) }

function Get-NodePath {
  $c = Get-Command node -ErrorAction SilentlyContinue | Select-Object -First 1
  if ($c) { return $c.Source }
  if (Test-Path -LiteralPath 'C:\Program Files\nodejs\node.exe') { return 'C:\Program Files\nodejs\node.exe' }
  return $null
}

# Runs node with arguments, output to files (no 2>&1 on a native command in 5.1). Returns the exit code.
function Invoke-Node([string[]]$ArgList, [string]$Tag) {
  $node = Get-NodePath
  if (-not $node) { return -1 }
  New-Item -ItemType Directory -Force -Path $Work | Out-Null
  $o = Join-Path $Work "$Tag.out.txt"; $e = Join-Path $Work "$Tag.err.txt"
  $quoted = @($ArgList | ForEach-Object { '"' + $_ + '"' })
  $p = Start-Process -FilePath $node -ArgumentList $quoted -Wait -PassThru -NoNewWindow -RedirectStandardOutput $o -RedirectStandardError $e
  foreach ($f in @($o, $e)) { if ((Test-Path $f) -and (Get-Item $f).Length -gt 0) { Get-Content -LiteralPath $f | ForEach-Object { Write-Host "     $_" } } }
  return $p.ExitCode
}

# The decoded system prompt of local/qwen-4-optimal from the hub yaml. Raw = the JSON string token exactly as in the yaml.
function Get-YamlPrompt {
  if (-not (Test-Path -LiteralPath $Yaml)) { throw "yaml not found: $Yaml" }
  $txt = [System.IO.File]::ReadAllText($Yaml, (New-Utf8))
  $lines = $txt -split "`r?`n"
  $idx = @()
  for ($i = 0; $i -lt $lines.Count; $i++) { if ($lines[$i] -match '^\s*-\s*key:\s*llm\.prediction\.systemPrompt\s*$') { $idx += $i } }
  if ($idx.Count -ne 1) { throw "expected exactly one llm.prediction.systemPrompt key in the yaml, found $($idx.Count)" }
  $m = [regex]::Match($lines[$idx[0] + 1], '^\s*value:\s*(".*")\s*$')
  if (-not $m.Success) { throw 'the line after llm.prediction.systemPrompt is not a one-line double-quoted value' }
  $raw = $m.Groups[1].Value
  $obj = ('{"v":' + $raw + '}') | ConvertFrom-Json
  return [pscustomobject]@{ Raw = $raw; Text = [string]$obj.v }
}

# The user's pasted prompt file, minus its one trailing newline.
function Get-MdPrompt {
  if (-not (Test-Path -LiteralPath $PromptMd)) { throw "prompt file not found: $PromptMd" }
  $t = [System.IO.File]::ReadAllText($PromptMd, (New-Utf8))
  if ($t.EndsWith("`r`n")) { $t = $t.Substring(0, $t.Length - 2) } elseif ($t.EndsWith("`n")) { $t = $t.Substring(0, $t.Length - 1) }
  return $t
}

# yaml string == md text == the pinned approved text. Throws when not (unless -AcceptNewYaml for the pin only).
function Assert-PromptSources([bool]$AcceptNew) {
  $y = Get-YamlPrompt
  $md = Get-MdPrompt
  $ysha = Get-Sha256Text $y.Text
  Info "yaml prompt : $($y.Text.Length) chars, sha256 $ysha"
  Info "md prompt   : $($md.Length) chars, sha256 $(Get-Sha256Text $md)"
  if (-not (Test-Same $y.Text $md)) { throw 'the yaml systemPrompt and the .md file are NOT identical (ordinal compare). Fix one of them first; nothing written.' }
  Ok 'yaml string == qwen-4-optimal-system-prompt.md (minus trailing newline), ordinal compare'
  if ($ysha -ne $PromptSha) {
    if ($AcceptNew) { Warn "the prompt differs from the one approved when this was prepared ($PromptSha); -AcceptNewYaml given, using the current yaml" }
    else { throw "the prompt differs from the one approved when this was prepared (sha256 $PromptSha, $PromptChars chars). Re-approve it, then pass -AcceptNewYaml. Nothing written." }
  } else { Ok 'prompt matches the approved sha256' }
  return $y
}

function New-SidecarText([string]$Raw) {
  $nameJson = '"' + $ModelName.Replace('\', '\\').Replace('"', '\"') + '"'
  return ('{' + "`r`n" + '  ' + $nameJson + ': ' + $Raw + "`r`n" + '}' + "`r`n")
}

# Reads the sidecar the way Bionic will (UTF-8 JSON) and returns the model's string, or $null.
function Read-SidecarPrompt([string]$Path) {
  if (-not (Test-Path -LiteralPath $Path)) { return $null }
  $o = [System.IO.File]::ReadAllText($Path, (New-Utf8)) | ConvertFrom-Json
  $p = $o.PSObject.Properties[$ModelName]
  if ($null -eq $p) { return $null }
  return [string]$p.Value
}

function Test-NodeSyntax([string]$File) {
  if (-not (Get-NodePath)) {
    if ($NoNodeCheck) { Warn 'node not found; syntax check skipped (-NoNodeCheck)'; return }
    throw 'node.exe not found, cannot syntax-check the patched app.js. Install Node or pass -NoNodeCheck. Nothing written.'
  }
  $code = Invoke-Node @('--check', $File) 'nodecheck'
  if ($code -ne 0) { throw "node --check failed on the patched app.js (exit $code). Nothing written." }
  Ok "node --check: $(Split-Path -Leaf $File) parses"
}
