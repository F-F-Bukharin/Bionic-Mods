<#
.SYNOPSIS
  Builds the Bionic laptop pack: stage\ + Bionic-Laptop-Pack-<date>.zip, from the LIVE paths on this desktop.

.DESCRIPTION
  Re-runnable. It rebuilds stage\ from scratch (only that folder is ever deleted), refreshes the desktop preset from the live
  hub model.yaml files, scrubs secrets out of the JSON configs it ships, verifies the Basalt zip against release.json and the
  renderer patch against the real Bionic bundle, scans the staged tree for secrets, writes MANIFEST.txt, then zips.
  It only READS from the source paths: no source file is modified, and it never starts kit, Basalt, llama-server, lms or Bionic.
  The build stops (no zip) if the scan finds a secret-looking literal or the value of a local secret file.

  Static files (README, LAPTOP-TUNING, installer, presets, patcher, get-basalt, start-basalt-laptop) live in .\templates\.

.EXAMPLE
  powershell -ExecutionPolicy Bypass -File C:\Users\Huntress\.lmstudio\laptop-pack\make-laptop-pack.ps1
#>
[CmdletBinding()]
param(
  [string]$Date = (Get-Date -Format 'yyyy-MM-dd'),
  [string]$BenchDir = 'C:\Users\Huntress\AppData\Local\Temp\claude\s\787220099962\scratchpad\mbench',
  [switch]$NoZip
)
$ErrorActionPreference = 'Stop'
trap { Write-Host ('FAILED at line ' + $_.InvocationInfo.ScriptLineNumber + ': ' + $_.InvocationInfo.Line.Trim() + '  ->  ' + $_.Exception.Message) -ForegroundColor Red; exit 1 }
$sw = [System.Diagnostics.Stopwatch]::StartNew()

$root  = $PSScriptRoot
$tpl   = Join-Path $root 'templates'
$stage = Join-Path $root 'stage'
$zipPath = Join-Path $root "Bionic-Laptop-Pack-$Date.zip"
$home_ = $env:USERPROFILE
$lms   = Join-Path $home_ '.lmstudio'
$claude = Join-Path $home_ '.claude'
$latin1 = [System.Text.Encoding]::GetEncoding(28591)
$utf8NoBom = New-Object System.Text.UTF8Encoding($false)

# ---- sources (live paths)
$src = @{
  kit      = Join-Path $claude 'mod-sources\qwen-kit'
  mods     = Join-Path $lms "apps\bionic\Bionic's Mods"
  imagegen = Join-Path $lms 'image-gen'
  hub      = Join-Path $lms 'hub\models\local'
  defaults = Join-Path $lms 'apps\bionic\.internal\user-concrete-model-default-config'
  extapi   = Join-Path $lms 'apps\bionic\external-api-models.json'
  moddata  = Join-Path $lms '.internal\model-data.json'
  backpref = Join-Path $lms 'apps\bionic\.internal\backend-preferences-v2.json'
  ngmcp    = Join-Path $lms 'apps\bionic\.internal\ng-mcp.json'
  origjs   = Join-Path $lms 'archive\basalt-stock-2026-12-18\main_window.js.orig'
  patchjs  = Join-Path $env:LOCALAPPDATA 'Programs\Bionic\resources\app\.webpack-bionic\renderer\main_window.js.basalt-local-patched'
  bionicpkg = Join-Path $env:LOCALAPPDATA 'Programs\Bionic\resources\app\package.json'
  basalt   = Join-Path $lms 'basalt'
  atlas    = Join-Path $lms 'atlas'
  bench    = $BenchDir
  opti     = Join-Path $env:LOCALAPPDATA 'Programs\Opti-Loader'
}

# ---- bookkeeping
$included = New-Object System.Collections.Generic.List[string]     # staged relative paths
$missing  = New-Object System.Collections.Generic.List[string]
$excluded = New-Object System.Collections.Generic.List[string]
$scrubLog = New-Object System.Collections.Generic.List[string]
$notes    = New-Object System.Collections.Generic.List[string]

function Say([string]$m) { Write-Host $m }

# ---- exclusion rules (applied to every file, on its path relative to its source root)
$exclNames = @('token.js', '.sdkey', 'settings.json')
$exclExt   = @('.gguf', '.basalt', '.safetensors', '.log')
$exclSeg   = @('credentials', '.venv', 'target', 'node_modules', '__pycache__', 'conversations', 'chats', '.git')
function Get-ExclusionReason([string]$rel, [long]$len) {
  $name = Split-Path -Leaf $rel
  if ($exclNames -contains $name.ToLowerInvariant()) { return "name $name" }
  if ($name -like 'lms-key*') { return 'lms-key file' }
  $ext = [System.IO.Path]::GetExtension($name).ToLowerInvariant()
  if ($exclExt -contains $ext) { return "extension $ext" }
  if ($ext -eq '.bin' -and $len -gt 5MB) { return 'large .bin' }
  foreach ($seg in ($rel -split '[\\/]')) { if ($exclSeg -contains $seg.ToLowerInvariant()) { return "folder $seg" } }
  return $null
}

function Add-File([string]$from, [string]$relDst, [string]$relSrc) {
  if (-not (Test-Path -LiteralPath $from)) { $missing.Add($from); return }
  $fi = Get-Item -LiteralPath $from
  $why = Get-ExclusionReason $(if ($relSrc) { $relSrc } else { $fi.Name }) $fi.Length
  if ($why) { $excluded.Add("$from ($why)"); return }
  $dst = Join-Path $stage $relDst
  $dir = Split-Path -Parent $dst
  if (-not (Test-Path -LiteralPath $dir)) { New-Item -ItemType Directory -Force -Path $dir | Out-Null }
  Copy-Item -LiteralPath $from -Destination $dst -Force
  $included.Add($relDst)
}

function Add-Tree([string]$fromDir, [string]$relDstDir, [scriptblock]$filter) {
  if (-not (Test-Path -LiteralPath $fromDir)) { $missing.Add($fromDir); return }
  $base = (Get-Item -LiteralPath $fromDir).FullName.TrimEnd('\')
  foreach ($f in (Get-ChildItem -LiteralPath $fromDir -Recurse -File -Force)) {
    $rel = $f.FullName.Substring($base.Length).TrimStart('\')
    if ($filter -and -not (& $filter $rel $f)) { continue }
    Add-File $f.FullName (Join-Path $relDstDir $rel) $rel
  }
}

function Add-Text([string]$relDst, [string]$text) {
  $dst = Join-Path $stage $relDst
  $dir = Split-Path -Parent $dst
  if (-not (Test-Path -LiteralPath $dir)) { New-Item -ItemType Directory -Force -Path $dir | Out-Null }
  [System.IO.File]::WriteAllText($dst, $text, $utf8NoBom)
  $included.Add($relDst)
}

# ---- JSON scrub: any string value of a field named like apiKey/token/secret/password/key becomes ""
$scrubRx = '(?i)(?<pre>"(?<n>[^"\\]*(?:api[-_ ]?key|token|secret|passw(?:or)?d|credential|bearer|authorization|private[-_ ]?key|access[-_ ]?key)[^"\\]*|key)"\s*:\s*)"(?<v>(?:[^"\\]|\\.)*)"'
function Get-ScrubbedJson([string]$path, [string]$label) {
  $text = [System.IO.File]::ReadAllText($path, [System.Text.Encoding]::UTF8)
  $ev = [System.Text.RegularExpressions.MatchEvaluator]{
    param($m)
    if ($m.Groups['v'].Value -ne '') { $scrubLog.Add(("{0}: field '{1}'" -f $label, $m.Groups['n'].Value)); return $m.Groups['pre'].Value + '""' }
    return $m.Value
  }
  $out = [regex]::Replace($text, $scrubRx, $ev)
  $null = $out | ConvertFrom-Json     # still valid JSON, or this throws
  return $out
}

# =====================================================================================================================
Say "== make-laptop-pack $Date  (root $root)"
if (-not (Test-Path -LiteralPath $tpl)) { throw "templates folder missing: $tpl" }
if ((Split-Path -Leaf $root) -ne 'laptop-pack') { throw "refusing to run: this script must live in a folder named laptop-pack (found $root)" }
if (Test-Path -LiteralPath $stage) { Remove-Item -LiteralPath $stage -Recurse -Force }
New-Item -ItemType Directory -Force -Path $stage | Out-Null

# ---------------------------------------------------------------- 1. kit
Say '[1] kit'
$kit = $src.kit
$kitExe = Join-Path $kit 'bin\kit.exe'
$kitInfo = 'kit.exe missing'
$kitHasGate = $false
if (Test-Path -LiteralPath $kitExe) {
  $ki = Get-Item -LiteralPath $kitExe
  Add-File $kitExe 'kit\bin\kit.exe' 'bin\kit.exe'
  $kb = $latin1.GetString([System.IO.File]::ReadAllBytes($kitExe))
  $kitHasGate = $kb.Contains('KIT_BASALT_IDLE_MIN')
  $newest = Get-ChildItem -LiteralPath (Join-Path $kit 'src') -File | Sort-Object LastWriteTime -Descending | Select-Object -First 1
  $kitInfo = 'built ' + $ki.LastWriteTime.ToString('yyyy-MM-dd HH:mm') + ', ' + $ki.Length + ' bytes; the "kit --basalt" gate is ' + $(if ($kitHasGate) { 'in' } else { 'NOT in' }) + ' this binary'
  if ($newest -and $newest.LastWriteTime -gt $ki.LastWriteTime) {
    $kitInfo += '; src is newer: ' + $newest.Name + ' ' + $newest.LastWriteTime.ToString('yyyy-MM-dd HH:mm')
    $notes.Add("kit.exe ($($ki.LastWriteTime.ToString('yyyy-MM-dd HH:mm'))) is older than src\$($newest.Name) ($($newest.LastWriteTime.ToString('yyyy-MM-dd HH:mm'))); gate in binary: $kitHasGate")
  }
} else { $missing.Add($kitExe) }
Add-Tree (Join-Path $kit 'src') 'kit\src' $null
Add-File (Join-Path $kit 'Cargo.toml') 'kit\Cargo.toml' 'Cargo.toml'
Add-File (Join-Path $kit 'Cargo.lock') 'kit\Cargo.lock' 'Cargo.lock'
Add-Tree (Join-Path $kit 'assets') 'kit\assets' $null
Add-Tree (Join-Path $kit 'tools') 'kit\tools' $null
foreach ($md in (Get-ChildItem -LiteralPath $kit -File -Force | Where-Object { $_.Extension -ieq '.md' })) { Add-File $md.FullName ('kit\' + $md.Name) $md.Name }
Add-Tree (Join-Path $kit 'dist') 'kit\dist' { param($rel, $f) ($f.Extension -ieq '.md') -and ($rel -notlike 'kit\source\*') }

# ---------------------------------------------------------------- 2. Bionic mods + image-gen
Say "[2] Bionic's Mods, image-gen"
Add-Tree $src.mods "bionic\Bionic's Mods" $null
if (Test-Path -LiteralPath $src.imagegen) {
  foreach ($f in (Get-ChildItem -LiteralPath $src.imagegen -File -Force | Where-Object { @('.js', '.md') -contains $_.Extension.ToLowerInvariant() })) {
    Add-File $f.FullName ('image-gen\' + $f.Name) $f.Name
  }
} else { $missing.Add($src.imagegen) }

# ---------------------------------------------------------------- 3. hub entries
Say '[3] hub entries'
foreach ($m in 'mistral-5-nano-optimal', 'qwen-4-optimal', 'spark-optimal', 'nanbeige-optimal', 'gpt4chan-meme') {
  foreach ($n in 'model.yaml', 'manifest.json') { Add-File (Join-Path $src.hub "$m\$n") "hub\models\local\$m\$n" "$m\$n" }
}

# ---------------------------------------------------------------- 4. per-model defaults (.json only)
Say '[4] per-model default configs'
Add-Tree $src.defaults 'bionic\.internal\user-concrete-model-default-config' { param($rel, $f) $f.Extension -ieq '.json' }

# ---------------------------------------------------------------- 5. reference copies (scrubbed)
Say '[5] reference copies (scrubbed)'
foreach ($r in @(@($src.extapi, 'external-api-models.json'), @($src.moddata, 'model-data.json'), @($src.backpref, 'backend-preferences-v2.json'), @($src.ngmcp, 'ng-mcp.json'))) {
  if (Test-Path -LiteralPath $r[0]) { Add-Text ('reference\' + $r[1]) (Get-ScrubbedJson $r[0] $r[1]) } else { $missing.Add($r[0]) }
}

# ---------------------------------------------------------------- 6. renderer Local-tab patch
Say '[6] renderer patch'
$patcherTpl = Join-Path $tpl 'apply-local-tab-patch.ps1'
$pt = [System.IO.File]::ReadAllText($patcherTpl)
$find = [regex]::Match($pt, "(?m)^\`$find\s*=\s*'([^']*)'").Groups[1].Value
$repl = [regex]::Match($pt, "(?m)^\`$replace\s*=\s*'([^']*)'").Groups[1].Value
$stockSha = [regex]::Match($pt, "(?m)^\`$stockSha\s*=\s*'([0-9A-F]{64})'").Groups[1].Value
$patchedSha = [regex]::Match($pt, "(?m)^\`$patchedSha\s*=\s*'([0-9A-F]{64})'").Groups[1].Value
$bionicVer = 'unknown'
if (Test-Path -LiteralPath $src.bionicpkg) { $bionicVer = ((Get-Content -LiteralPath $src.bionicpkg -Raw | ConvertFrom-Json).version) }
if ((Test-Path -LiteralPath $src.origjs) -and (Test-Path -LiteralPath $src.patchjs)) {
  if (-not ('ByteDiff' -as [type])) {
    Add-Type -TypeDefinition 'using System; public static class ByteDiff { public static long[] Range(byte[] a, byte[] b) { int n = Math.Min(a.Length, b.Length); long f = -1, l = -1; for (int i = 0; i < n; i++) { if (a[i] != b[i]) { if (f < 0) f = i; l = i + 1; } } return new long[] { f, l }; } }'
  }
  $a = [System.IO.File]::ReadAllBytes($src.origjs)
  $b = [System.IO.File]::ReadAllBytes($src.patchjs)
  $shaA = (Get-FileHash -LiteralPath $src.origjs -Algorithm SHA256).Hash
  $shaB = (Get-FileHash -LiteralPath $src.patchjs -Algorithm SHA256).Hash
  $rng = [ByteDiff]::Range($a, $b)
  $ok = ($a.Length -eq $b.Length) -and ($rng[0] -ge 0)
  $verified = $false
  if ($ok) {
    $ta = $latin1.GetString($a)
    $i1 = $ta.IndexOf($find, [System.StringComparison]::Ordinal)
    $i2 = if ($i1 -ge 0) { $ta.IndexOf($find, $i1 + 1, [System.StringComparison]::Ordinal) } else { -1 }
    if ($i1 -ge 0 -and $i2 -lt 0) {
      $tn = $ta.Substring(0, $i1) + $repl + $ta.Substring($i1 + $find.Length)
      $hn = ([System.BitConverter]::ToString([System.Security.Cryptography.SHA256]::Create().ComputeHash($latin1.GetBytes($tn)))).Replace('-', '')
      $verified = ($hn -eq $shaB) -and ($shaA -eq $stockSha) -and ($shaB -eq $patchedSha)
    }
    $c0 = [Math]::Max(0, $rng[0] - 70); $c1 = [Math]::Min($a.Length, $rng[1] + 70)
    $lineA = $latin1.GetString($a, $c0, $c1 - $c0)
    $lineB = $latin1.GetString($b, $c0, $c1 - $c0)
    $diff = @(
      "Bionic renderer patch: external API models (Basalt, 'Qwen 4 Optimal-B') under the Local tab of the model picker.",
      "Bionic version when this was made: $bionicVer   file: resources\app\.webpack-bionic\renderer\main_window.js",
      "main_window.js is an 8.5 MB minified one-liner, so the bundle is not shipped: this is the whole difference (1 hunk).",
      "Apply with apply-local-tab-patch.ps1 (verifies the hash first, backs up, -Undo restores). Verified by make-laptop-pack.ps1: replacing the",
      "search string in the stock file gives the patched file byte for byte: $verified.",
      '',
      "--- main_window.js   stock,   SHA-256 $shaA   ($($a.Length) bytes)",
      "+++ main_window.js   patched, SHA-256 $shaB   ($($b.Length) bytes)",
      "@@ byte offset $($rng[0]), $($rng[1] - $rng[0]) bytes differ, file size unchanged @@",
      '-' + $lineA,
      '+' + $lineB,
      '',
      'Search string (must occur exactly once):',
      $find,
      'Replacement (same length, "externalApi" moves from the cloud list to the local list):',
      $repl
    ) -join "`r`n"
    Add-Text 'bionic\renderer-patch\local-tab.diff.txt' ($diff + "`r`n")
    if (-not $verified) { $notes.Add('renderer patch: the live .orig/.patched files do not match the constants in apply-local-tab-patch.ps1 (Bionic updated?): re-derive the search string from local-tab.diff.txt') }
  } else { $notes.Add('renderer patch: .orig and .basalt-local-patched are identical or differ in size; no diff written') }
} else { $missing.Add($src.origjs); $missing.Add($src.patchjs) }
Add-File $patcherTpl 'bionic\renderer-patch\apply-local-tab-patch.ps1' 'apply-local-tab-patch.ps1'

# ---------------------------------------------------------------- 7. Basalt (no engine binaries beyond the release zip)
Say '[7] basalt'
$bs = $src.basalt
foreach ($f in (Get-ChildItem -LiteralPath $bs -File -Force | Where-Object { $_.Extension -ieq '.ps1' -or $_.Name -ieq 'configs.txt' -or $_.Extension -ieq '.md' })) { Add-File $f.FullName ('basalt\' + $f.Name) $f.Name }
Add-File (Join-Path $bs 'dist\release.json') 'basalt\dist\release.json' 'release.json'
Add-File (Join-Path $bs 'dist\release.json.minisig') 'basalt\dist\release.json.minisig' 'release.json.minisig'
$relJsonPath = Join-Path $bs 'dist\release.json'
$bzip = Join-Path $bs 'dist\basalt-v0.10.0-windows-x64.zip'
if ((Test-Path -LiteralPath $relJsonPath) -and (Test-Path -LiteralPath $bzip)) {
  $rel = Get-Content -LiteralPath $relJsonPath -Raw | ConvertFrom-Json
  $asset = $rel.assets | Where-Object { $_.name -eq 'basalt-v0.10.0-windows-x64.zip' } | Select-Object -First 1
  $got = (Get-FileHash -LiteralPath $bzip -Algorithm SHA256).Hash.ToLowerInvariant()
  if ($got -ne ([string]$asset.sha256).ToLowerInvariant()) { throw "basalt zip SHA-256 $got does not match release.json $($asset.sha256): not shipping it" }
  if ((Get-Item -LiteralPath $bzip).Length -ne [long]$asset.size) { throw 'basalt zip size does not match release.json' }
  Say "    basalt zip verified against release.json ($got)"
  $dst = Join-Path $stage 'basalt\dist\basalt-v0.10.0-windows-x64.zip'
  Copy-Item -LiteralPath $bzip -Destination $dst -Force
  $included.Add('basalt\dist\basalt-v0.10.0-windows-x64.zip')
} else { $missing.Add($bzip) }
Add-File (Join-Path $bs 'models\SHA256SUMS.txt') 'basalt\model-notes\desktop-nvfp4-SHA256SUMS.txt' 'SHA256SUMS.txt'
Add-File (Join-Path $bs 'models\laptop\README.md') 'basalt\model-notes\laptop-iq3xxs-README.md' 'README.md'
Add-File (Join-Path $bs 'models\laptop\SHA256SUMS.txt') 'basalt\model-notes\laptop-iq3xxs-SHA256SUMS.txt' 'SHA256SUMS.txt'
Add-File (Join-Path $tpl 'get-basalt.ps1') 'basalt\get-basalt.ps1' 'get-basalt.ps1'
Add-File (Join-Path $tpl 'start-basalt-laptop.ps1') 'basalt\start-basalt-laptop.ps1' 'start-basalt-laptop.ps1'

# ---------------------------------------------------------------- 8. atlas docs
Say '[8] atlas'
if (Test-Path -LiteralPath $src.atlas) {
  foreach ($f in (Get-ChildItem -LiteralPath $src.atlas -File -Force | Where-Object { $_.Extension -ieq '.md' })) { Add-File $f.FullName ('atlas\' + $f.Name) $f.Name }
} else { $missing.Add($src.atlas) }

# ---------------------------------------------------------------- 9. benchmark harness
Say '[9] bench'
if (Test-Path -LiteralPath $src.bench) {
  foreach ($f in (Get-ChildItem -LiteralPath $src.bench -File -Force | Where-Object { @('.py', '.ps1') -contains $_.Extension.ToLowerInvariant() -or $_.Name -ieq 'results.jsonl' })) { Add-File $f.FullName ('bench\' + $f.Name) $f.Name }
} else { $missing.Add($src.bench) }

# ---------------------------------------------------------------- 10. tools
Say '[10] tools'
Add-File (Join-Path $src.opti 'opti-loader.exe') 'tools\opti-loader.exe' 'opti-loader.exe'
Add-File (Join-Path $src.opti 'config.txt') 'tools\config.desktop-reference.txt' 'config.desktop-reference.txt'
$geDir = $null
if (Test-Path -LiteralPath $src.ngmcp) {
  $ng = Get-Content -LiteralPath $src.ngmcp -Raw | ConvertFrom-Json
  foreach ($s in $ng.servers) {
    if ($s.name -eq 'good-enough' -and $s.connection.args) { $geDir = Split-Path -Parent ([string]$s.connection.args[0]) }
  }
}
if (-not $geDir) { $geDir = Join-Path $claude 'mod-sources\good-enough'; $notes.Add('good-enough folder taken from the default path (not found in ng-mcp.json)') }
foreach ($n in 'server_lite.py', 'test_lite.py') { Add-File (Join-Path $geDir $n) "tools\good-enough\$n" $n }

# ---------------------------------------------------------------- templates -> pack root, presets
Say '[11] templates, presets'
$kitLine = $kitInfo
$readme = [System.IO.File]::ReadAllText((Join-Path $tpl 'README.md')).Replace('{{PACKDATE}}', $Date).Replace('{{KITEXE}}', $kitLine)
Add-Text 'README.md' $readme
Add-File (Join-Path $tpl 'LAPTOP-TUNING.md') 'LAPTOP-TUNING.md' 'LAPTOP-TUNING.md'
Add-File (Join-Path $tpl 'install.ps1') 'install.ps1' 'install.ps1'
Add-File (Join-Path $tpl 'presets\apply-preset.ps1') 'presets\apply-preset.ps1' 'apply-preset.ps1'
Add-File (Join-Path $tpl 'presets\laptop-rtx5070ti-12gb.json') 'presets\laptop-rtx5070ti-12gb.json' 'laptop-rtx5070ti-12gb.json'

# desktop preset: take the load/sampling values from the live hub yaml files where they differ from the template
$LiveKeys = [ordered]@{
  autoFit = 'llm.load.llama.autoFit'; contextLength = 'llm.load.contextLength'; autoFitMinContextLength = 'llm.load.autoFitMinContextLength'
  offloadRatio = 'llm.load.llama.acceleration.offloadRatio'; numParallelSessions = 'llm.load.numParallelSessions'; useUnifiedKvCache = 'llm.load.useUnifiedKvCache'
  offloadKVCacheToGpu = 'llm.load.offloadKVCacheToGpu'; flashAttention = 'llm.load.llama.flashAttention'
  kCacheQuantizationType = 'llm.load.llama.kCacheQuantizationType'; vCacheQuantizationType = 'llm.load.llama.vCacheQuantizationType'
  tryMmap = 'llm.load.llama.tryMmap'; keepModelInMemory = 'llm.load.llama.keepModelInMemory'; evalBatchSize = 'llm.load.llama.evalBatchSize'
  physicalBatchSize = 'llm.load.llama.physicalBatchSize'; cpuThreadPoolSize = 'llm.load.llama.cpuThreadPoolSize'; moeCacheMiB = 'llm.load.moeCacheMiB'
  numCpuExpertLayersRatio = 'llm.load.numCpuExpertLayersRatio'
  temperature = 'llm.prediction.temperature'; topK = 'llm.prediction.topKSampling'; topP = 'llm.prediction.topPSampling'; minP = 'llm.prediction.minPSampling'
  repeatPenalty = 'llm.prediction.repeatPenalty'; presencePenalty = 'llm.prediction.llama.presencePenalty'; reasoningBudgetTokens = 'llm.prediction.reasoning.budgetTokens'
}
function Get-LiveYaml([string]$path, [string[]]$wanted) {
  $h = @{}
  $lines = [System.IO.File]::ReadAllText($path, [System.Text.Encoding]::UTF8) -split '\r?\n'
  for ($i = 0; $i -lt $lines.Count - 1; $i++) {
    if ($lines[$i] -notmatch '^      - key: (\S+)\s*$') { continue }
    $k = $Matches[1]
    if ($wanted -notcontains $k) { continue }
    if ($lines[$i + 1] -match '^        value:\s*(.*)$') {
      $raw = $Matches[1].Trim()
      try { $v = ('{"v":' + $raw + '}' | ConvertFrom-Json).v } catch { continue }
      if ($v -is [System.Management.Automation.PSCustomObject] -and $null -ne $v.PSObject.Properties['value']) { $v = $v.value }
      $h[$k] = $v
    }
  }
  return $h
}
$dTplPath = Join-Path $tpl 'presets\desktop-rtx5080-16gb.json'
$dObj = [System.IO.File]::ReadAllText($dTplPath) | ConvertFrom-Json
$refresh = New-Object System.Collections.Generic.List[string]
foreach ($mp in @($dObj.models.PSObject.Properties)) {
  $yaml = Join-Path $src.hub "$($mp.Name)\model.yaml"
  if (-not (Test-Path -LiteralPath $yaml)) { continue }
  $live = Get-LiveYaml $yaml @($LiveKeys.Values)
  foreach ($grp in 'load', 'sampling') {
    $g = $mp.Value.$grp
    if ($null -eq $g) { continue }
    foreach ($p in @($g.PSObject.Properties)) {
      $key = $LiveKeys[$p.Name]
      if ($key -and $live.ContainsKey($key)) {
        $a1 = ConvertTo-Json -InputObject $p.Value -Compress
        $b1 = ConvertTo-Json -InputObject $live[$key] -Compress
        if ($a1 -ne $b1) { $refresh.Add("$($mp.Name).$($p.Name): $a1 -> $b1"); $g.($p.Name) = $live[$key] }
      }
    }
  }
}
if ($refresh.Count -gt 0) {
  $dObj | Add-Member -NotePropertyName liveRefresh -NotePropertyValue ($refresh.ToArray()) -Force
  Add-Text 'presets\desktop-rtx5080-16gb.json' ((ConvertTo-Json -InputObject $dObj -Depth 20) + "`r`n")
  Say "    desktop preset: $($refresh.Count) value(s) refreshed from the live yaml"
} else {
  Add-File $dTplPath 'presets\desktop-rtx5080-16gb.json' 'desktop-rtx5080-16gb.json'
  Say '    desktop preset: matches the live hub yaml files (0 refreshed)'
}
# every preset must be valid JSON
foreach ($pj in 'presets\desktop-rtx5080-16gb.json', 'presets\laptop-rtx5070ti-12gb.json') { $null = [System.IO.File]::ReadAllText((Join-Path $stage $pj)) | ConvertFrom-Json }

# =====================================================================================================================
# safety assertions on the staged tree
Say '[12] checks'
$stageFull = (Get-Item -LiteralPath $stage).FullName.TrimEnd('\')
$allStaged = @(Get-ChildItem -LiteralPath $stage -Recurse -File -Force)
foreach ($f in $allStaged) {
  $rel = $f.FullName.Substring($stageFull.Length).TrimStart('\')
  $why = Get-ExclusionReason $rel $f.Length
  if ($why) { throw "staged file breaks an exclusion rule: $rel ($why)" }
  if ($f.Length -gt 5MB -and $rel -ne 'basalt\dist\basalt-v0.10.0-windows-x64.zip') { throw "unexpected large file in the pack: $rel ($($f.Length) bytes)" }
}

# ---- security scan
$textExt = @('.md', '.txt', '.json', '.jsonl', '.js', '.ps1', '.py', '.rs', '.toml', '.lock', '.yaml', '.yml', '.b64', '.minisig', '.diff', '.html', '.css')
$strict = [ordered]@{
  'sk- style key'     = 'sk-[A-Za-z0-9_-]{20,}'
  'hf_ token'         = '\bhf_[A-Za-z0-9]{30,}'
  'github token'      = '\bgh[pousr]_[A-Za-z0-9]{30,}'
  'aws key id'        = '\bAKIA[0-9A-Z]{16}\b'
  'google api key'    = '\bAIza[0-9A-Za-z_-]{35}'
  'slack token'       = '\bxox[abprs]-[A-Za-z0-9-]{10,}'
  'jwt'               = '\beyJ[A-Za-z0-9_-]{10,}\.[A-Za-z0-9_-]{10,}\.'
  'private key block' = '-----BEGIN [A-Z ]*PRIVATE KEY-----'
  'bearer literal'    = 'Bearer\s+[A-Za-z0-9._~+/=-]{20,}'
  'webhook url'       = 'discord(?:app)?\.com/api/webhooks/'
  'literal assignment'= '(?i)["'']?\b(?:api[-_]?key|token|secret|passw(?:or)?d|authorization)["'']?\s*[:=]\s*["''][^"''\s]{8,}["'']'
}
$secretValues = New-Object System.Collections.Generic.List[string]
$secretSources = @(
  (Join-Path $lms 'image-gen\.sdkey'), (Join-Path $lms 'image-gen\token.js'), (Join-Path $lms '.internal\lms-key-2')
)
foreach ($d in (Join-Path $lms '.internal'), (Join-Path $lms 'credentials'), (Join-Path $lms 'apps\bionic\credentials')) {
  if (Test-Path -LiteralPath $d) { foreach ($f in (Get-ChildItem -LiteralPath $d -File -Force -ErrorAction SilentlyContinue | Where-Object { $_.Name -like 'lms-key*' -or $d -like '*credentials' })) { $secretSources += $f.FullName } }
}
$nSecretFiles = 0
foreach ($sf in ($secretSources | Select-Object -Unique)) {
  if (-not (Test-Path -LiteralPath $sf)) { continue }
  $fi = Get-Item -LiteralPath $sf
  if ($fi.Length -gt 262144) { continue }
  $nSecretFiles++
  $t = [System.IO.File]::ReadAllText($sf).Trim()
  # candidates: the whole content, quoted strings inside it, and random-looking tokens (letters AND digits, 16+ chars).
  # Plain words such as the 'window.__kitImagesToken=' prefix of token.js are not secrets and are not searched for.
  if ($t.Length -ge 8 -and $t.Length -le 200) { $secretValues.Add($t) }
  foreach ($m in [regex]::Matches($t, '"([^"\r\n]{8,})"')) { if (-not $secretValues.Contains($m.Groups[1].Value)) { $secretValues.Add($m.Groups[1].Value) } }
  foreach ($m in [regex]::Matches($t, '[A-Za-z0-9_\-\.=+/]{16,}')) {
    if ($m.Value -match '[0-9]' -and $m.Value -match '[A-Za-z]' -and -not $secretValues.Contains($m.Value)) { $secretValues.Add($m.Value) }
  }
}
$hexRx = [regex]'\b[0-9a-fA-F]{32,}\b'
$b64Rx = [regex]'[A-Za-z0-9+/=_-]{60,}'
$wordRx = [regex]'(?i)\b(?:\w*key\w*|\w*token\w*|\w*secret\w*|\w*password\w*)\b'
$scan = New-Object System.Collections.Generic.List[string]
$bad = New-Object System.Collections.Generic.List[string]
$hexRows = New-Object System.Collections.Generic.List[string]
$b64Rows = New-Object System.Collections.Generic.List[string]
$wordRows = New-Object System.Collections.Generic.List[string]
$valueHits = 0
$scanned = 0
foreach ($f in $allStaged) {
  if ($textExt -notcontains $f.Extension.ToLowerInvariant() -or $f.Length -gt 5MB) { continue }
  $rel = $f.FullName.Substring($stageFull.Length).TrimStart('\')
  $scanned++
  $t = [System.IO.File]::ReadAllText($f.FullName, [System.Text.Encoding]::UTF8)
  foreach ($k in $strict.Keys) {
    $ms = [regex]::Matches($t, $strict[$k])
    if ($ms.Count -gt 0) { $bad.Add("$rel : $k x$($ms.Count)") }
  }
  foreach ($sv in $secretValues) { if ($t.IndexOf($sv, [System.StringComparison]::Ordinal) -ge 0) { $valueHits++; $bad.Add("$rel : contains the value of a local secret file (length $($sv.Length))") } }
  $hx = $hexRx.Matches($t)
  if ($hx.Count -gt 0) {
    $lens = ($hx | ForEach-Object { $_.Value.Length } | Group-Object | ForEach-Object { "$($_.Name) chars x$($_.Count)" }) -join ', '
    $ctx = ($hx | Select-Object -First 3 | ForEach-Object { $s = [Math]::Max(0, $_.Index - 14); ($t.Substring($s, $_.Index - $s) -replace '[^A-Za-z0-9 _:=-]', ' ').Trim() }) -join ' | '
    $hexRows.Add("$rel : $($hx.Count) hex string(s) [$lens]; preceded by: $ctx")
  }
  $b6 = $b64Rx.Matches($t) | Where-Object { $_.Value -notmatch '^[0-9a-fA-F]+$' }
  if (@($b6).Count -gt 0) { $b64Rows.Add("$rel : $(@($b6).Count) long base64-like run(s), longest $((@($b6) | ForEach-Object { $_.Value.Length } | Measure-Object -Maximum).Maximum) chars") }
  $wc = $wordRx.Matches($t)
  if ($wc.Count -gt 0) { $wordRows.Add(('{0,5}  {1}   ({2})' -f $wc.Count, $rel, (($wc | ForEach-Object { $_.Value.ToLowerInvariant() } | Group-Object | Sort-Object Count -Descending | Select-Object -First 4 | ForEach-Object { "$($_.Name) x$($_.Count)" }) -join ', '))) }
}
$scan.Add("Security scan of stage\ ($scanned text files, $nSecretFiles local secret file(s) read in memory and searched for; values never printed)")
$scan.Add("STRICT secret patterns + local secret values: $($bad.Count) hit(s)")
foreach ($b in $bad) { $scan.Add("  !! $b") }
$scan.Add("scrubbed JSON fields: $($scrubLog.Count)"); foreach ($s in $scrubLog) { $scan.Add("  scrubbed $s") }
$scan.Add("long hex strings (>=32 chars): $($hexRows.Count) file(s)"); foreach ($r in $hexRows) { $scan.Add("  $r") }
$scan.Add("long base64-like runs (>=60 chars, non-hex): $($b64Rows.Count) file(s)"); foreach ($r in $b64Rows) { $scan.Add("  $r") }
$scan.Add("files mentioning key/token/secret/password words: $($wordRows.Count)")
foreach ($r in ($wordRows | Sort-Object -Descending | Select-Object -First 25)) { $scan.Add("  $r") }
$scanText = $scan -join "`r`n"
[System.IO.File]::WriteAllText((Join-Path $root 'scan-report.txt'), $scanText + "`r`n", $utf8NoBom)
Say $scanText
if ($bad.Count -gt 0) { throw "security scan found $($bad.Count) problem(s) (see scan-report.txt): not building the zip" }

# ---------------------------------------------------------------- MANIFEST.txt
Say '[13] MANIFEST'
$mf = New-Object System.Collections.Generic.List[string]
$mf.Add("Bionic laptop pack $Date - every file with size (bytes) and SHA-256. MANIFEST.txt itself is not listed.")
$mf.Add('No model weights (.gguf/.basalt/.safetensors), no keys/tokens/settings/conversations/logs. Verify an extracted pack with: Get-FileHash <file> -Algorithm SHA256')
$mf.Add('')
$sha = [System.Security.Cryptography.SHA256]::Create()
$allStaged = @(Get-ChildItem -LiteralPath $stage -Recurse -File -Force | Sort-Object FullName)
foreach ($f in $allStaged) {
  $rel = $f.FullName.Substring($stageFull.Length).TrimStart('\')
  if ($rel -eq 'MANIFEST.txt') { continue }
  $fs = [System.IO.File]::OpenRead($f.FullName)
  try { $h = ([System.BitConverter]::ToString($sha.ComputeHash($fs))).Replace('-', '').ToLowerInvariant() } finally { $fs.Dispose() }
  $mf.Add(('{0}  {1,12}  {2}' -f $h, $f.Length, $rel.Replace('\', '/')))
}
[System.IO.File]::WriteAllText((Join-Path $stage 'MANIFEST.txt'), (($mf -join "`r`n") + "`r`n"), $utf8NoBom)

# ---------------------------------------------------------------- zip (forward-slash entry names; the release zip is stored, text deflated)
if (-not $NoZip) {
  Say "[14] zip -> $zipPath"
  Add-Type -AssemblyName System.IO.Compression
  Add-Type -AssemblyName System.IO.Compression.FileSystem
  if (Test-Path -LiteralPath $zipPath) { Remove-Item -LiteralPath $zipPath -Force }
  $files = @(Get-ChildItem -LiteralPath $stage -Recurse -File -Force | Sort-Object FullName)
  $zfs = [System.IO.File]::Open($zipPath, [System.IO.FileMode]::CreateNew)
  try {
    $za = New-Object System.IO.Compression.ZipArchive($zfs, [System.IO.Compression.ZipArchiveMode]::Create, $false)
    try {
      foreach ($f in $files) {
        $rel = $f.FullName.Substring($stageFull.Length).TrimStart('\').Replace('\', '/')
        $lvl = if ($f.Extension -ieq '.zip' -or $f.Extension -ieq '.webp' -or $f.Extension -ieq '.png') { [System.IO.Compression.CompressionLevel]::NoCompression } else { [System.IO.Compression.CompressionLevel]::Optimal }
        $e = $za.CreateEntry($rel, $lvl)
        $e.LastWriteTime = [DateTimeOffset]$f.LastWriteTime
        $es = $e.Open(); $is = [System.IO.File]::OpenRead($f.FullName)
        try { $is.CopyTo($es) } finally { $is.Dispose(); $es.Dispose() }
      }
    } finally { $za.Dispose() }
  } finally { $zfs.Dispose() }
  # verify: entry count, names, lengths
  $z = [System.IO.Compression.ZipFile]::OpenRead($zipPath)
  try {
    if ($z.Entries.Count -ne $files.Count) { throw "zip has $($z.Entries.Count) entries, expected $($files.Count)" }
    foreach ($e in $z.Entries) {
      if ($e.FullName.Contains('\')) { throw "backslash in entry name $($e.FullName)" }
      if ($e.FullName -match '\.(gguf|basalt|safetensors)$') { throw "model file in zip: $($e.FullName)" }
      $p = Join-Path $stage ($e.FullName.Replace('/', '\'))
      if ($e.Length -ne (Get-Item -LiteralPath $p).Length) { throw "length mismatch for $($e.FullName)" }
    }
  } finally { $z.Dispose() }
  $zi = Get-Item -LiteralPath $zipPath
  Say ("    {0}  {1:N0} bytes ({2:N1} MB), {3} files" -f $zi.FullName, $zi.Length, ($zi.Length / 1MB), $files.Count)
}

# ---------------------------------------------------------------- summary
Say ''
Say '== SUMMARY'
Say ("files staged: {0}   stage size: {1:N1} MB   time: {2:N0} s" -f $allStaged.Count, (($allStaged | Measure-Object Length -Sum).Sum / 1MB), $sw.Elapsed.TotalSeconds)
Say ('kit.exe: ' + $kitInfo)
Say ("missing sources ({0}):" -f $missing.Count); foreach ($m in $missing) { Say "  $m" }
Say ("excluded by rule ({0}):" -f $excluded.Count); foreach ($m in $excluded) { Say "  $m" }
Say ("notes ({0}):" -f $notes.Count); foreach ($m in $notes) { Say "  $m" }
exit 0
