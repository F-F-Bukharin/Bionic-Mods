<#
.SYNOPSIS
  Applies a tuned preset (presets\*.json) so the settings found by hours of benchmarks do not have to be found again.

.DESCRIPTION
  For every model in the preset (hub entries: mistral-5-nano-optimal, qwen-4-optimal, spark-optimal, nanbeige-optimal,
  gpt4chan-meme) it writes the load and sampling values into
    <LmsRoot>\hub\models\local\<model>\model.yaml                (set, or added when the key is missing)
    <LmsRoot>\apps\bionic\.internal\user-concrete-model-default-config\<...>.gguf.json   (only keys already there)
    <LmsRoot>\.internal\model-data.json                           (engineOverride of local/<model>)
  and, for Basalt, writes <LmsRoot>\basalt\preset-flags.txt and updates maxContextLength of the "Qwen 4 Optimal-B"
  entry of apps\bionic\external-api-models.json if that entry exists.
  The kit gate environment variables are only PRINTED, as a block to paste: this script sets no environment variable.

  Every file is backed up first to <LmsRoot>\archive\preset-backup-<timestamp>\ (same relative path) and the script
  refuses to write while Bionic.exe runs. Nothing is written when any check fails. -WhatIf shows the plan only.
  System prompts, chat templates and custom fields in the yaml files are never touched.

.EXAMPLE
  .\apply-preset.ps1 -Preset .\desktop-rtx5080-16gb.json -WhatIf
  .\apply-preset.ps1 -Preset .\laptop-rtx5070ti-12gb.json
  .\apply-preset.ps1 -Preset .\laptop-rtx5070ti-12gb.json -Only spark-optimal,nanbeige-optimal
#>
[CmdletBinding(SupportsShouldProcess = $true)]
param(
  [Parameter(Mandatory = $true)][string]$Preset,
  [string]$LmsRoot = (Join-Path $env:USERPROFILE '.lmstudio'),
  [string[]]$Only,
  [switch]$IncludeNonFitting
)

$ErrorActionPreference = 'Stop'
$Only = @($Only | ForEach-Object { $_ -split ',' } | Where-Object { $_ })      # "-Only a,b" also works through powershell -File
$inv = [System.Globalization.CultureInfo]::InvariantCulture
$utf8NoBom = New-Object System.Text.UTF8Encoding($false)

# friendly name -> key, 1 = the value is stored as {"checked":true,"value":X}
$LoadMap = [ordered]@{
  autoFit                  = @('llm.load.llama.autoFit', 0)
  contextLength            = @('llm.load.contextLength', 0)
  autoFitMinContextLength  = @('llm.load.autoFitMinContextLength', 0)
  offloadRatio             = @('llm.load.llama.acceleration.offloadRatio', 0)
  numParallelSessions      = @('llm.load.numParallelSessions', 0)
  useUnifiedKvCache        = @('llm.load.useUnifiedKvCache', 0)
  offloadKVCacheToGpu      = @('llm.load.offloadKVCacheToGpu', 0)
  flashAttention           = @('llm.load.llama.flashAttention', 0)
  kCacheQuantizationType   = @('llm.load.llama.kCacheQuantizationType', 1)
  vCacheQuantizationType   = @('llm.load.llama.vCacheQuantizationType', 1)
  tryMmap                  = @('llm.load.llama.tryMmap', 0)
  keepModelInMemory        = @('llm.load.llama.keepModelInMemory', 0)
  evalBatchSize            = @('llm.load.llama.evalBatchSize', 0)
  physicalBatchSize        = @('llm.load.llama.physicalBatchSize', 0)
  cpuThreadPoolSize        = @('llm.load.llama.cpuThreadPoolSize', 0)
  moeCacheMiB              = @('llm.load.moeCacheMiB', 0)
  numCpuExpertLayersRatio  = @('llm.load.numCpuExpertLayersRatio', 0)
}
$SampMap = [ordered]@{
  temperature           = @('llm.prediction.temperature', 0)
  topK                  = @('llm.prediction.topKSampling', 0)
  topP                  = @('llm.prediction.topPSampling', 1)
  minP                  = @('llm.prediction.minPSampling', 1)
  repeatPenalty         = @('llm.prediction.repeatPenalty', 1)
  presencePenalty       = @('llm.prediction.llama.presencePenalty', 1)
  reasoningBudgetTokens = @('llm.prediction.reasoning.budgetTokens', 1)
}

function Get-Prop($o, [string]$n) {
  if ($null -ne $o -and $null -ne $o.PSObject.Properties[$n]) { return $o.$n }
  return $null
}

function Format-Scalar($v) {
  if ($v -is [bool]) { if ($v) { return 'true' } else { return 'false' } }
  if ($v -is [string]) { return ConvertTo-Json -InputObject $v -Compress }
  if ($v -is [double] -or $v -is [single] -or $v -is [decimal]) { return ([double]$v).ToString('R', $inv) }
  return ([string]([System.Convert]::ToString($v, $inv)))
}

function Format-YamlValue($v, [int]$wrapped) {
  $s = Format-Scalar $v
  if ($wrapped -eq 1) { return '{"checked":true,"value":' + $s + '}' }
  return $s
}

function Read-TextFile([string]$path) {
  $bytes = [System.IO.File]::ReadAllBytes($path)
  $bom = ($bytes.Length -ge 3 -and $bytes[0] -eq 0xEF -and $bytes[1] -eq 0xBB -and $bytes[2] -eq 0xBF)
  $text = [System.Text.Encoding]::UTF8.GetString($bytes)
  if ($bom) { $text = $text.Substring(1) }
  return [pscustomobject]@{ Text = $text; Bom = $bom }
}

function Write-TextFile([string]$path, [string]$text, [bool]$bom) {
  $enc = New-Object System.Text.UTF8Encoding($bom)
  [System.IO.File]::WriteAllText($path, $text, $enc)
}

# Sets (or adds) one field of config.<section>.fields in a hub model.yaml held as a list of lines.
# Returns @{Action='same'|'set'|'added'; Old=...}
function Set-YamlField([System.Collections.Generic.List[string]]$Lines, [string]$Section, [string]$Key, [string]$ValueText) {
  $cfg = -1
  for ($i = 0; $i -lt $Lines.Count; $i++) { if ($Lines[$i] -match '^config:\s*$') { $cfg = $i; break } }
  if ($cfg -lt 0) { throw "no 'config:' block" }
  $secStart = -1
  for ($i = $cfg + 1; $i -lt $Lines.Count; $i++) {
    if ($Lines[$i] -match '^[A-Za-z]') { break }
    if ($Lines[$i] -match ('^  ' + [regex]::Escape($Section) + ':\s*$')) { $secStart = $i; break }
  }
  if ($secStart -lt 0) { throw ("no '" + $Section + ":' block under config:") }
  $secEnd = $Lines.Count
  for ($i = $secStart + 1; $i -lt $Lines.Count; $i++) {
    if ($Lines[$i] -match '^[A-Za-z]' -or $Lines[$i] -match '^  [A-Za-z]') { $secEnd = $i; break }
  }
  $keyRx = '^      - key: ' + [regex]::Escape($Key) + '\s*$'
  $lastValue = -1
  for ($i = $secStart + 1; $i -lt $secEnd; $i++) {
    if ($Lines[$i] -match '^        value:') { $lastValue = $i }
    if ($Lines[$i] -match $keyRx) {
      if ($i + 1 -ge $secEnd -or $Lines[$i + 1] -notmatch '^        value:') { throw "key $Key has no value line" }
      $old = $Lines[$i + 1].Substring($Lines[$i + 1].IndexOf('value:') + 6).Trim()
      if ($old -eq $ValueText) { return @{ Action = 'same'; Old = $old } }
      $Lines[$i + 1] = '        value: ' + $ValueText
      return @{ Action = 'set'; Old = $old }
    }
  }
  if ($lastValue -lt 0) {
    $fieldsIdx = -1
    for ($i = $secStart + 1; $i -lt $secEnd; $i++) { if ($Lines[$i] -match '^    fields:\s*$') { $fieldsIdx = $i; break } }
    if ($fieldsIdx -lt 0) { throw "no fields: list in $Section" }
    $lastValue = $fieldsIdx
  }
  $Lines.Insert($lastValue + 1, '        value: ' + $ValueText)
  $Lines.Insert($lastValue + 1, '      - key: ' + $Key)
  return @{ Action = 'added'; Old = $null }
}

function Test-BionicRunning {
  return @(Get-Process -Name 'Bionic' -ErrorAction SilentlyContinue).Count -gt 0
}

# ---------------------------------------------------------------- load and validate the preset
function Stop-WithError([string]$msg, [int]$code) {
  Write-Host ('ERROR ' + $msg) -ForegroundColor Red
  exit $code
}

if (-not (Test-Path -LiteralPath $Preset)) { Stop-WithError "Preset file not found: $Preset" 2 }
$presetObj = $null
try {
  $presetObj = (Read-TextFile (Resolve-Path -LiteralPath $Preset).Path).Text | ConvertFrom-Json
} catch {
  Stop-WithError "Preset is not valid JSON: $($_.Exception.Message)" 2
}
if ($null -eq (Get-Prop $presetObj 'models')) { Stop-WithError "Preset has no 'models' object." 2 }

$lmsFull = [System.IO.Path]::GetFullPath($LmsRoot)
$defaultRoot = [System.IO.Path]::GetFullPath((Join-Path $env:USERPROFILE '.lmstudio'))
$realRoot = ($lmsFull.TrimEnd('\') -ieq $defaultRoot.TrimEnd('\'))
if (-not (Test-Path -LiteralPath $lmsFull)) { Stop-WithError "LM Studio / Bionic root not found: $lmsFull" 2 }
if ($realRoot -and -not $WhatIfPreference -and (Test-BionicRunning)) {
  Stop-WithError 'Bionic.exe is running. Quit Bionic from the tray first (it rewrites these files), then run this again.' 3
}
if ($realRoot -and $WhatIfPreference -and (Test-BionicRunning)) { Write-Warning 'Bionic.exe is running: a real run would refuse. Showing the plan only.' }

$errors = New-Object System.Collections.Generic.List[string]
$warnings = New-Object System.Collections.Generic.List[string]
$plan = New-Object System.Collections.Generic.List[object]   # @{Path; Kind; Text; Bom; Bytes; Changes}
$report = New-Object System.Collections.Generic.List[string]

$hubRoot = Join-Path $lmsFull 'hub\models\local'
$cfgRoot = Join-Path $lmsFull 'apps\bionic\.internal\user-concrete-model-default-config'
$mdPath = Join-Path $lmsFull '.internal\model-data.json'
$engineEdits = New-Object System.Collections.Generic.List[object]

$modelProps = @($presetObj.models.PSObject.Properties)
$names = @($modelProps | ForEach-Object { $_.Name })
if ($Only) { foreach ($o in $Only) { if ($names -notcontains $o) { $errors.Add("-Only names '$o', which is not in the preset (has: $($names -join ', '))") } } }

foreach ($mp in $modelProps) {
  $name = $mp.Name
  $m = $mp.Value
  if ($Only -and ($Only -notcontains $name)) { continue }
  $doApply = $true
  if ($null -ne (Get-Prop $m 'apply') -and -not [bool]$m.apply) { $doApply = $false }
  if (-not $doApply -and -not $IncludeNonFitting) {
    $report.Add("SKIP  $name  (apply:false in this preset - does not fit this machine; -IncludeNonFitting to force)")
    continue
  }
  $yamlPath = Join-Path $hubRoot "$name\model.yaml"
  $manifestPath = Join-Path $hubRoot "$name\manifest.json"
  if (-not (Test-Path -LiteralPath $yamlPath)) {
    $errors.Add("hub model '$name' is not installed ($yamlPath missing): run install.ps1 first, or pass -Only to leave it out")
    continue
  }
  if (Test-Path -LiteralPath $manifestPath) {
    try { $null = (Read-TextFile $manifestPath).Text | ConvertFrom-Json } catch { $errors.Add("$manifestPath is not valid JSON: $($_.Exception.Message)") }
  } else { $warnings.Add("$name has no manifest.json") }

  # the ordered list of (section, key, wrapped, value)
  $items = New-Object System.Collections.Generic.List[object]
  foreach ($grp in @(@('load', $LoadMap, 'load'), @('sampling', $SampMap, 'operation'))) {
    $src = Get-Prop $m $grp[0]
    if ($null -eq $src) { continue }
    foreach ($p in $src.PSObject.Properties) {
      if (-not $grp[1].Contains($p.Name)) { $errors.Add("$name.$($grp[0]): unknown setting '$($p.Name)' (known: $($grp[1].Keys -join ', '))"); continue }
      $def = $grp[1][$p.Name]
      $items.Add([pscustomobject]@{ Section = $grp[2]; Key = $def[0]; Wrapped = [int]$def[1]; Value = $p.Value; Friendly = $p.Name })
    }
  }
  $raw = Get-Prop $m 'load_raw'
  if ($null -ne $raw) {
    foreach ($p in $raw.PSObject.Properties) {
      if ($p.Name -notmatch '^llm\.') { $errors.Add("$name.load_raw: '$($p.Name)' is not an llm.* key"); continue }
      $items.Add([pscustomobject]@{ Section = 'load'; Key = $p.Name; Wrapped = 0; Value = $p.Value; Friendly = $p.Name })
    }
  }

  # -- hub model.yaml
  $f = Read-TextFile $yamlPath
  $nl = if ($f.Text.Contains("`r`n")) { "`r`n" } else { "`n" }
  $lines = New-Object 'System.Collections.Generic.List[string]'
  $lines.AddRange([string[]]([regex]::Split($f.Text, '\r?\n')))
  $changes = New-Object System.Collections.Generic.List[string]
  try {
    foreach ($it in $items) {
      $vt = Format-YamlValue $it.Value $it.Wrapped
      $r = Set-YamlField $lines $it.Section $it.Key $vt
      if ($r.Action -ne 'same') { $changes.Add(('{0} {1}: {2} -> {3}' -f $r.Action, $it.Key, $r.Old, $vt)) }
    }
  } catch { $errors.Add("$yamlPath : $($_.Exception.Message)"); continue }
  if ($changes.Count -gt 0) {
    $plan.Add([pscustomobject]@{ Path = $yamlPath; Kind = 'text'; Text = ($lines -join $nl); Bom = $f.Bom; Changes = $changes })
  }
  $report.Add(('MODEL {0}: {1} yaml change(s){2}' -f $name, $changes.Count, $(if ($changes.Count -eq 0) { ' (already matches)' } else { '' })))

  # -- concrete default configs (only keys that exist)
  $conc = Get-Prop $m 'concrete'
  if ($null -ne $conc) {
    foreach ($rel in @($conc)) {
      $cp = Join-Path $cfgRoot $rel
      if (-not (Test-Path -LiteralPath $cp)) { $warnings.Add("$name : concrete config not installed, skipped: $rel"); continue }
      try { $cobj = (Read-TextFile $cp).Text | ConvertFrom-Json } catch { $errors.Add("$cp is not valid JSON: $($_.Exception.Message)"); continue }
      $cch = New-Object System.Collections.Generic.List[string]
      foreach ($it in $items) {
        $sec = Get-Prop $cobj $it.Section
        $flds = Get-Prop $sec 'fields'
        if ($null -eq $flds) { continue }
        foreach ($fld in @($flds)) {
          if ($fld.key -ne $it.Key) { continue }
          $newVal = $it.Value
          if ($it.Wrapped -eq 1) { $newVal = [pscustomobject][ordered]@{ checked = $true; value = $it.Value } }
          $oldJ = ConvertTo-Json -InputObject $fld.value -Compress -Depth 5
          $newJ = ConvertTo-Json -InputObject $newVal -Compress -Depth 5
          if ($oldJ -ne $newJ) { $fld.value = $newVal; $cch.Add(('set {0}: {1} -> {2}' -f $it.Key, $oldJ, $newJ)) }
        }
      }
      if ($cch.Count -gt 0) {
        $plan.Add([pscustomobject]@{ Path = $cp; Kind = 'text'; Text = (ConvertTo-Json -InputObject $cobj -Depth 20); Bom = $false; Changes = $cch })
      }
      $report.Add(('       concrete {0}: {1} change(s)' -f $rel, $cch.Count))
    }
  }

  # -- engine override
  $eng = Get-Prop $m 'engine'
  if ($null -ne $eng) {
    $engineEdits.Add([pscustomobject]@{ Model = "local/$name"; Name = $eng.name; Version = $eng.version })
    $edir = Join-Path $lmsFull ('extensions\backends\' + $eng.name + '-' + $eng.version)
    if (-not (Test-Path -LiteralPath $edir)) { $warnings.Add("engine $($eng.name) $($eng.version) (for $name) is not installed under extensions\backends: install it from Bionic > Runtime first, or the override will not load") }
  }
}

# -- model-data.json (engine overrides)
if ($engineEdits.Count -gt 0) {
  $mch = New-Object System.Collections.Generic.List[string]
  if (Test-Path -LiteralPath $mdPath) {
    try { $md = (Read-TextFile $mdPath).Text | ConvertFrom-Json } catch { $errors.Add("$mdPath is not valid JSON: $($_.Exception.Message)"); $md = $null }
  } else {
    $md = ('{"json":[],"meta":{"values":["map"]}}' | ConvertFrom-Json)
  }
  if ($null -ne $md) {
    $arr = New-Object System.Collections.Generic.List[object]
    foreach ($e in @($md.json)) { $arr.Add($e) }
    foreach ($ee in $engineEdits) {
      $found = $false
      foreach ($e in $arr) {
        if ($e[0] -eq $ee.Model) {
          $found = $true
          $newO = [pscustomobject][ordered]@{ name = $ee.Name; version = $ee.Version }
          $oldO = Get-Prop $e[1] 'engineOverride'
          if ($null -ne $oldO -and $oldO.name -eq $ee.Name -and $oldO.version -eq $ee.Version) { break }
          if ($null -ne $oldO) { $e[1].engineOverride = $newO } else { Add-Member -InputObject $e[1] -NotePropertyName engineOverride -NotePropertyValue $newO }
          $mch.Add(('set {0}.engineOverride -> {1} {2}' -f $ee.Model, $ee.Name, $ee.Version))
          break
        }
      }
      if (-not $found) {
        $entry = [pscustomobject][ordered]@{ engineOverride = [pscustomobject][ordered]@{ name = $ee.Name; version = $ee.Version } }
        $arr.Add([object[]]@($ee.Model, $entry))
        $mch.Add(('added {0}.engineOverride -> {1} {2}' -f $ee.Model, $ee.Name, $ee.Version))
      }
    }
    if ($mch.Count -gt 0) {
      $md.json = $arr.ToArray()
      $plan.Add([pscustomobject]@{ Path = $mdPath; Kind = 'text'; Text = (ConvertTo-Json -InputObject $md -Depth 20 -Compress); Bom = $false; Changes = $mch })
    }
    $report.Add(('ENGINES model-data.json: {0} change(s)' -f $mch.Count))
  }
}

# -- Basalt flags file and the external API entry
$bas = Get-Prop $presetObj 'basalt'
$flagsPath = Join-Path $lmsFull 'basalt\preset-flags.txt'
if ($null -ne $bas -and $null -ne (Get-Prop $bas 'serve_flags')) {
  $ftxt = @(
    "# Basalt serve flags from preset '$($presetObj.name)' ($($presetObj.status))",
    "# Written by presets\apply-preset.ps1. start-basalt-laptop.ps1 reads every non-comment line of this file.",
    "# Fallback KV: $(Get-Prop $bas 'kv_fallback_flags')",
    ($bas.serve_flags + ' ' + (Get-Prop $bas 'sampling_flags')).Trim()
  ) -join "`r`n"
  $plan.Add([pscustomobject]@{ Path = $flagsPath; Kind = 'text'; Text = ($ftxt + "`r`n"); Bom = $false; Changes = @('write ' + $bas.serve_flags) })
  $report.Add("BASALT preset-flags.txt: $($bas.serve_flags)")

  $ext = Get-Prop $bas 'external_api_model'
  $extPath = Join-Path $lmsFull 'apps\bionic\external-api-models.json'
  if ($null -ne $ext) {
    if (Test-Path -LiteralPath $extPath) {
      $et = (Read-TextFile $extPath)
      $rx = '("' + [regex]::Escape($ext.entry) + '"\s*:\s*\{[^{}]*?"maxContextLength"\s*:\s*)(\d+)'
      $mm = [regex]::Match($et.Text, $rx)
      if ($mm.Success) {
        if ($mm.Groups[2].Value -ne [string]$ext.maxContextLength) {
          $newText = $et.Text.Substring(0, $mm.Groups[2].Index) + [string]$ext.maxContextLength + $et.Text.Substring($mm.Groups[2].Index + $mm.Groups[2].Length)
          $plan.Add([pscustomobject]@{ Path = $extPath; Kind = 'text'; Text = $newText; Bom = $et.Bom; Changes = @("set $($ext.entry).maxContextLength $($mm.Groups[2].Value) -> $($ext.maxContextLength)") })
        }
        $report.Add("EXTERNAL API '$($ext.entry)': maxContextLength $($ext.maxContextLength)")
      } else { $warnings.Add("external-api-models.json has no '$($ext.entry)' entry: copy it from reference\external-api-models.json, then run this again") }
    } else { $warnings.Add("external-api-models.json not found ($extPath): Bionic creates it on first start; run this again after adding the Basalt entry from reference\") }
  }
}

# ---------------------------------------------------------------- report, stop on errors
Write-Host ''
Write-Host "Preset: $($presetObj.name)   status: $($presetObj.status)"
Write-Host "Root:   $lmsFull"
foreach ($r in $report) { Write-Host $r }
foreach ($p in $plan) {
  Write-Host ('  FILE ' + $p.Path)
  foreach ($c in $p.Changes) { Write-Host ('       ' + $c) }
}
foreach ($w in $warnings) { Write-Warning $w }
if ($errors.Count -gt 0) {
  foreach ($e in $errors) { Write-Host ('ERROR ' + $e) -ForegroundColor Red }
  Write-Host 'Nothing was written.' -ForegroundColor Red
  exit 2
}
if ($plan.Count -eq 0) { Write-Host 'Everything already matches this preset. Nothing to write.' }

# ---------------------------------------------------------------- back up, then write
if ($plan.Count -gt 0) {
  $stamp = Get-Date -Format 'yyyyMMdd-HHmmss'
  $bdir = Join-Path $lmsFull "archive\preset-backup-$stamp"
  $backedUp = 0
  foreach ($p in $plan) {
    if ($p.Path -eq $flagsPath -and -not (Test-Path -LiteralPath $p.Path)) { continue }
    if (-not (Test-Path -LiteralPath $p.Path)) { continue }
    $rel = $p.Path.Substring($lmsFull.TrimEnd('\').Length).TrimStart('\')
    $dst = Join-Path $bdir $rel
    if ($PSCmdlet.ShouldProcess($p.Path, "back up to $dst")) {
      New-Item -ItemType Directory -Force -Path (Split-Path -Parent $dst) | Out-Null
      Copy-Item -LiteralPath $p.Path -Destination $dst -Force
      $backedUp++
    }
  }
  foreach ($p in $plan) {
    if ($PSCmdlet.ShouldProcess($p.Path, 'write preset values')) {
      New-Item -ItemType Directory -Force -Path (Split-Path -Parent $p.Path) | Out-Null
      Write-TextFile $p.Path $p.Text $p.Bom
    }
  }
  if ($backedUp -gt 0) {
    $undo = "Undo: copy the files under this folder back over the same relative paths in $lmsFull (the preset-flags.txt file had no earlier version)."
    [System.IO.File]::WriteAllText((Join-Path $bdir 'UNDO.txt'), $undo + "`r`n", $utf8NoBom)
    Write-Host "Backups: $bdir"
  }
}

# ---------------------------------------------------------------- the gate environment block (printed, never set)
$genv = Get-Prop $presetObj 'gate_env'
if ($null -ne $genv) {
  Write-Host ''
  Write-Host '# ---- kit gate environment for this preset (NOT set by this script; paste into PowerShell, then restart kit/Bionic) ----'
  foreach ($p in $genv.PSObject.Properties) {
    $val = [Environment]::ExpandEnvironmentVariables([string]$p.Value)
    if ($val -eq '') {
      Write-Host ("[Environment]::SetEnvironmentVariable('{0}', `$null, 'User')   # empty on purpose: removes it" -f $p.Name)
    } else {
      Write-Host ("[Environment]::SetEnvironmentVariable('{0}', '{1}', 'User')" -f $p.Name, $val.Replace("'", "''"))
    }
  }
  $opt = Get-Prop $presetObj 'gate_env_optional'
  if ($null -ne $opt) {
    foreach ($p in $opt.PSObject.Properties) {
      Write-Host ("# optional (see gate_env_note in the preset): [Environment]::SetEnvironmentVariable('{0}', '{1}', 'User')" -f $p.Name, ([string]$p.Value).Replace("'", "''"))
    }
  }
  $note = Get-Prop $presetObj 'gate_env_note'
  if ($note) { Write-Host ('# note: ' + $note) }
  Write-Host '# -------------------------------------------------------------------------------------------------------------------'
}
if ($null -ne $bas) {
  Write-Host ('Basalt flags in basalt\preset-flags.txt: ' + $bas.serve_flags)
  $kvn = Get-Prop $bas 'kv_note'
  if ($kvn) { Write-Host ('KV note: ' + $kvn) }
}
exit 0
