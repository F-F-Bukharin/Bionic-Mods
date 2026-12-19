<#
.SYNOPSIS
  Installs the Bionic laptop pack: copies its files into %USERPROFILE%\.lmstudio\ and %USERPROFILE%\.claude\mod-sources\.

.DESCRIPTION
  * Every file that would be OVERWRITTEN with different content is first copied to
      %USERPROFILE%\.lmstudio\archive\laptop-pack-backup-<timestamp>\...   (files with identical content are skipped).
  * -WhatIf prints the plan (what is new, what would be replaced) and writes nothing.
  * Refuses to run while Bionic.exe is running (it keeps Bionic's Mods and the hub entries open).
  * Never writes into a model folder (<LmsRoot>\models, <LmsRoot>\basalt\models, models-archive) and never writes a model
    file (.gguf .basalt .safetensors).
  * Does NOT apply the Bionic renderer patch, does NOT register any autostart, does NOT set environment variables,
    does NOT start anything. It prints how to do each of those at the end.
  * reference\ is never installed (those are desktop copies for reading).
  * Scripts in basalt\ that name C:\Users\Huntress are rewritten to this user's profile on the way in.

  Groups: kit, mods, imagegen, hub, defaults, basalt, atlas, bench, tools, patch, presets.   -Skip kit,atlas leaves them out.
#>
[CmdletBinding(SupportsShouldProcess = $true)]
param(
  [string]$LmsRoot = (Join-Path $env:USERPROFILE '.lmstudio'),
  [string]$KitRoot = (Join-Path $env:USERPROFILE '.claude\mod-sources\qwen-kit'),
  [string]$GoodEnoughRoot = (Join-Path $env:USERPROFILE '.claude\mod-sources\good-enough'),
  [string[]]$Skip = @()
)
$ErrorActionPreference = 'Stop'
$Skip = @($Skip | ForEach-Object { $_ -split ',' } | Where-Object { $_ })     # "-Skip kit,atlas" also works through powershell -File
$pack = $PSScriptRoot
$stamp = Get-Date -Format 'yyyyMMdd-HHmmss'
$backupRoot = Join-Path $LmsRoot "archive\laptop-pack-backup-$stamp"
$oldUser = 'C:\Users\Huntress'

$defaultRoot = [System.IO.Path]::GetFullPath((Join-Path $env:USERPROFILE '.lmstudio')).TrimEnd('\')
$realRoot = ([System.IO.Path]::GetFullPath($LmsRoot).TrimEnd('\') -ieq $defaultRoot)
if ($realRoot -and @(Get-Process -Name 'Bionic' -ErrorAction SilentlyContinue).Count -gt 0) {
  if ($WhatIfPreference) { Write-Warning 'Bionic.exe is running: a real run would refuse. Showing the plan only.' }
  else { Write-Host 'Bionic.exe is running. Quit Bionic completely (tray icon too), then run install.ps1 again.' -ForegroundColor Red; exit 3 }
}

# group -> source folder in the pack, destination folder, rewrite user paths in .ps1
$groups = @(
  @{ Name = 'kit';      Src = 'kit';                                              Dst = $KitRoot;                                                           Rewrite = $false },
  @{ Name = 'mods';     Src = "bionic\Bionic's Mods";                             Dst = (Join-Path $LmsRoot "apps\bionic\Bionic's Mods");                   Rewrite = $false },
  @{ Name = 'imagegen'; Src = 'image-gen';                                        Dst = (Join-Path $LmsRoot 'image-gen');                                   Rewrite = $false },
  @{ Name = 'hub';      Src = 'hub\models\local';                                 Dst = (Join-Path $LmsRoot 'hub\models\local');                            Rewrite = $false },
  @{ Name = 'defaults'; Src = 'bionic\.internal\user-concrete-model-default-config'; Dst = (Join-Path $LmsRoot 'apps\bionic\.internal\user-concrete-model-default-config'); Rewrite = $false },
  @{ Name = 'basalt';   Src = 'basalt';                                           Dst = (Join-Path $LmsRoot 'basalt');                                      Rewrite = $true },
  @{ Name = 'atlas';    Src = 'atlas';                                            Dst = (Join-Path $LmsRoot 'atlas');                                       Rewrite = $false },
  @{ Name = 'bench';    Src = 'bench';                                            Dst = (Join-Path $LmsRoot 'bench');                                       Rewrite = $false },
  @{ Name = 'tools';    Src = 'tools';                                            Dst = (Join-Path $LmsRoot 'tools');                                       Rewrite = $false },
  @{ Name = 'patch';    Src = 'bionic\renderer-patch';                            Dst = (Join-Path $LmsRoot 'renderer-patch');                              Rewrite = $false },
  @{ Name = 'presets';  Src = 'presets';                                          Dst = (Join-Path $LmsRoot 'presets');                                     Rewrite = $false }
)

$modelDirs = @(
  (Join-Path $LmsRoot 'models'),
  (Join-Path $LmsRoot 'basalt\models'),
  (Join-Path $LmsRoot 'models-archive')
) | ForEach-Object { [System.IO.Path]::GetFullPath($_).TrimEnd('\') + '\' }
$modelExt = @('.gguf', '.basalt', '.safetensors')

function Test-ForbiddenTarget([string]$path) {
  $full = [System.IO.Path]::GetFullPath($path)
  foreach ($d in $modelDirs) { if ($full.StartsWith($d, [System.StringComparison]::OrdinalIgnoreCase)) { return "inside a model folder ($d)" } }
  if ($modelExt -contains [System.IO.Path]::GetExtension($full).ToLowerInvariant()) { return 'a model file extension' }
  return $null
}

# .NET hashing on purpose: under -WhatIf, Get-FileHash returns nothing
$sha256 = [System.Security.Cryptography.SHA256]::Create()
function Get-FileSha([string]$p) {
  $fs = [System.IO.File]::OpenRead($p)
  try { return ([System.BitConverter]::ToString($sha256.ComputeHash($fs))).Replace('-', '') } finally { $fs.Dispose() }
}
function Get-BytesSha([byte[]]$b) { return ([System.BitConverter]::ToString($sha256.ComputeHash($b))).Replace('-', '') }

$latin1 = [System.Text.Encoding]::GetEncoding(28591)
$failed = New-Object System.Collections.Generic.List[string]
$tot = @{ new = 0; replace = 0; same = 0; skipped = 0 }
$rewriteTo = $env:USERPROFILE

foreach ($g in $groups) {
  if ($Skip -contains $g.Name) { Write-Host ("[{0}] skipped by -Skip" -f $g.Name); continue }
  $srcDir = Join-Path $pack $g.Src
  if (-not (Test-Path -LiteralPath $srcDir)) { Write-Host ("[{0}] not in this pack ({1}): skipped" -f $g.Name, $g.Src); continue }
  $files = @(Get-ChildItem -LiteralPath $srcDir -Recurse -File -Force)
  $nNew = 0; $nRep = 0; $nSame = 0
  $ops = New-Object System.Collections.Generic.List[object]
  foreach ($f in $files) {
    $rel = $f.FullName.Substring($srcDir.Length).TrimStart('\')
    # tools\good-enough goes to mod-sources\good-enough (below), not into <LmsRoot>\tools
    if ($g.Name -eq 'tools' -and $rel -like 'good-enough\*') { continue }
    $dst = Join-Path $g.Dst $rel
    $bad = Test-ForbiddenTarget $dst
    if ($bad) { Write-Host ("  REFUSED {0}: {1}" -f $dst, $bad) -ForegroundColor Red; $tot.skipped++; continue }
    $bytes = $null
    if ($g.Rewrite -and $f.Extension -ieq '.ps1' -and $rewriteTo -ine $oldUser) {
      $t = $latin1.GetString([System.IO.File]::ReadAllBytes($f.FullName))
      $t = [regex]::Replace($t, [regex]::Escape($oldUser), [System.Text.RegularExpressions.MatchEvaluator]{ param($m) $rewriteTo }, 'IgnoreCase')
      $bytes = $latin1.GetBytes($t)
    }
    $state = 'new'
    if (Test-Path -LiteralPath $dst) {
      $same = $false
      $di = Get-Item -LiteralPath $dst
      $srcLen = if ($bytes) { $bytes.Length } else { $f.Length }
      if ($di.Length -eq $srcLen) {
        $a = if ($bytes) { Get-BytesSha $bytes } else { Get-FileSha $f.FullName }
        $same = ($a -eq (Get-FileSha $dst))
      }
      $state = if ($same) { 'same' } else { 'replace' }
    }
    switch ($state) { 'new' { $nNew++ } 'replace' { $nRep++ } 'same' { $nSame++ } }
    if ($state -ne 'same') { $ops.Add([pscustomobject]@{ Src = $f.FullName; Dst = $dst; State = $state; Bytes = $bytes }) }
  }
  $tot.new += $nNew; $tot.replace += $nRep; $tot.same += $nSame
  Write-Host ("[{0}] {1} files: {2} new, {3} replaced (backed up), {4} identical -> {5}" -f $g.Name, $files.Count, $nNew, $nRep, $nSame, $g.Dst)
  foreach ($o in $ops) { if ($o.State -eq 'replace') { Write-Host ("       replaces {0}" -f $o.Dst) } }
  if ($ops.Count -eq 0) { continue }
  if (-not $PSCmdlet.ShouldProcess($g.Dst, ("install {0} file(s) of group '{1}'" -f $ops.Count, $g.Name))) { continue }
  foreach ($o in $ops) {
    try {
      if ($o.State -eq 'replace') {
        $bk = Join-Path $backupRoot ($o.Dst -replace '^[A-Za-z]:', '' -replace '^\\+', '')
        New-Item -ItemType Directory -Force -Path (Split-Path -Parent $bk) | Out-Null
        Copy-Item -LiteralPath $o.Dst -Destination $bk -Force
      }
      New-Item -ItemType Directory -Force -Path (Split-Path -Parent $o.Dst) | Out-Null
      if ($o.Bytes) { [System.IO.File]::WriteAllBytes($o.Dst, $o.Bytes) } else { Copy-Item -LiteralPath $o.Src -Destination $o.Dst -Force }
    } catch { $failed.Add(("{0}: {1}" -f $o.Dst, $_.Exception.Message)) }
  }
}

# good-enough lives under mod-sources, not under .lmstudio\tools
$ge = Join-Path $pack 'tools\good-enough'
if ((Test-Path -LiteralPath $ge) -and ($Skip -notcontains 'tools')) {
  $geFiles = @(Get-ChildItem -LiteralPath $ge -File)
  if ($PSCmdlet.ShouldProcess($GoodEnoughRoot, "copy good-enough server ($($geFiles.Count) files)")) {
    New-Item -ItemType Directory -Force -Path $GoodEnoughRoot | Out-Null
    foreach ($f in $geFiles) {
      $dst = Join-Path $GoodEnoughRoot $f.Name
      try {
        if ((Test-Path -LiteralPath $dst) -and (Get-FileSha $dst) -ne (Get-FileSha $f.FullName)) {
          $bk = Join-Path $backupRoot ($dst -replace '^[A-Za-z]:', '' -replace '^\\+', '')
          New-Item -ItemType Directory -Force -Path (Split-Path -Parent $bk) | Out-Null
          Copy-Item -LiteralPath $dst -Destination $bk -Force
        }
        Copy-Item -LiteralPath $f.FullName -Destination $dst -Force
      } catch { $failed.Add(("{0}: {1}" -f $dst, $_.Exception.Message)) }
    }
    Write-Host "[good-enough] copied to $GoodEnoughRoot"
  }
}

Write-Host ''
Write-Host ("Done: {0} new, {1} replaced, {2} identical, {3} refused." -f $tot.new, $tot.replace, $tot.same, $tot.skipped)
if (Test-Path -LiteralPath $backupRoot) { Write-Host "Backups of replaced files: $backupRoot" }
if ($failed.Count -gt 0) {
  Write-Host 'These files could not be written (in use? close Bionic/kit and run again):' -ForegroundColor Red
  $failed | ForEach-Object { Write-Host ('  ' + $_) -ForegroundColor Red }
  exit 1
}

Write-Host @"

NEXT STEPS (install.ps1 did none of these):
 1. Basalt engine (bundled zip, SHA-256 checked):
      & "$LmsRoot\basalt\get-basalt.ps1"
    then install 'uv' (https://docs.astral.sh/uv/) if missing; start-basalt-laptop.ps1 runs 'uv sync' once.
 2. Apply the laptop preset (Bionic closed). Plan first:
      & "$LmsRoot\presets\apply-preset.ps1" -Preset "$LmsRoot\presets\laptop-rtx5070ti-12gb.json" -WhatIf
      & "$LmsRoot\presets\apply-preset.ps1" -Preset "$LmsRoot\presets\laptop-rtx5070ti-12gb.json"
 3. Local-tab patch for Bionic's model picker (Bionic fully closed; backs up first):
      & "$LmsRoot\renderer-patch\apply-local-tab-patch.ps1" -WhatIf
      & "$LmsRoot\renderer-patch\apply-local-tab-patch.ps1"
 4. Model files are NOT in the pack. Laptop Basalt pack (27.9 GiB); check its SHA-256 against basalt\model-notes\:
      hf download raghualgt/Qwen4-35B-A3B-GSQ-RCO-IQ3_XXS-abliterated-Basalt --local-dir "$LmsRoot\basalt\models\laptop"
    llama.cpp models for the hub entries (Spark, Nanbeige, GPT4chan) come from the sources named in each model.yaml.
 5. kit: bin\kit.exe is the desktop's deployed build (README.md says its date and whether it has the 'kit --basalt' gate).
    To rebuild from src\ you need Rust: 'cargo build --release' in $KitRoot, then copy target\release\kit.exe over bin\kit.exe.
    kit's MCP servers go into Bionic through reference\ng-mcp.json (paths there are the desktop's: edit them).
 6. Autostart is NOT registered. If you want kit's gate at sign-in after building it (not run by this script):
      reg add HKCU\Software\Microsoft\Windows\CurrentVersion\Run /v QwenKitBasalt /t REG_SZ /d "\"$KitRoot\bin\kit.exe\" --basalt" /f
    Gate settings are environment variables: apply-preset.ps1 prints the block for your preset.
 7. Bionic's skill picker list is rebuilt from your skills folder: powershell -File "$KitRoot\tools\gen-skills-list.ps1".
Read LAPTOP-TUNING.md before the first load: 12 GB VRAM / 32 GB RAM changes what fits.
"@
exit 0
