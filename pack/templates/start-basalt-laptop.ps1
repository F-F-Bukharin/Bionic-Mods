# Starts Basalt local-only (127.0.0.1:8080) with the flags of the applied preset. Written for the laptop pack; same
# behaviour as the desktop's start-basalt.ps1 (kit's switch file, health wait, clean shutdown) but nothing is hard-coded
# to one user name or one model.
#
#   & "$env:USERPROFILE\.lmstudio\basalt\start-basalt-laptop.ps1"
#   & "...\start-basalt-laptop.ps1" -Model D:\models\x.basalt      # another pack
#   & "...\start-basalt-laptop.ps1" --spec 0                         # extra flags pass through after the preset's
#
# Flags: every non-comment line of basalt\preset-flags.txt (written by presets\apply-preset.ps1). Without that file the
# laptop defaults below are used. -Slots overrides --max-running in the flags (or $env:KIT_BASALT_SLOTS).
# Stop with Ctrl+C. Bionic should have no local model loaded while this runs (both need the GPU).
#
# kit's switch file, kit-use-basalt.txt (this folder): created once /health says the model is loaded and deleted when
# Basalt exits. While it exists kit sends its helper agents here and sizes them from /props and /metrics.
[CmdletBinding()]
param(
  [string]$Model,
  [int]$Port = 8080,
  [int]$Slots = 0,
  [Parameter(ValueFromRemainingArguments = $true)][string[]]$Extra
)

$ErrorActionPreference = 'Stop'
$base   = Join-Path $env:USERPROFILE '.lmstudio\basalt'
$root   = Get-ChildItem -LiteralPath (Join-Path $base 'v0.10.0') -Directory -ErrorAction SilentlyContinue | Where-Object { Test-Path (Join-Path $_.FullName 'bin\basalt.exe') } | Select-Object -First 1
if (-not $root) { Write-Host 'Basalt v0.10.0 is not unpacked. Run basalt\get-basalt.ps1 first.' -ForegroundColor Red; exit 1 }
$root = $root.FullName
if (-not $Model) { $Model = Join-Path $base 'models\laptop\Qwen4-35B-A3B-GSQ-RCO-IQ3_XXS-abliterated.basalt' }
if (-not (Test-Path -LiteralPath $Model)) {
  Write-Host "Model pack not found: $Model" -ForegroundColor Red
  Write-Host 'Laptop pack: hf download raghualgt/Qwen4-35B-A3B-GSQ-RCO-IQ3_XXS-abliterated-Basalt --local-dir "<basalt\models\laptop>"  (27.9 GiB; SHA-256 in models\laptop\SHA256SUMS.txt)'
  exit 1
}
$switch = Join-Path $base 'kit-use-basalt.txt'

$flagsFile = Join-Path $base 'preset-flags.txt'
$flagText = $null
if (Test-Path -LiteralPath $flagsFile) {
  $flagText = (Get-Content -LiteralPath $flagsFile | Where-Object { $_.Trim() -ne '' -and -not $_.TrimStart().StartsWith('#') }) -join ' '
}
if (-not $flagText) {
  $flagText = '--max-context 131072 --max-running 6 --kv nvfp4 --ple-io direct --temperature 1 --top-k 20 --top-p 0.95 --min-p 0.01 --presence-penalty 0 --repetition-penalty 1'
  Write-Host "[basalt] no preset-flags.txt: using the laptop defaults. Run presets\apply-preset.ps1 -Preset presets\laptop-rtx5070ti-12gb.json to write it."
}
$flags = @($flagText -split '\s+' | Where-Object { $_ -ne '' })
$slotsWanted = if ($Slots -gt 0) { $Slots } elseif ($env:KIT_BASALT_SLOTS) { [int]$env:KIT_BASALT_SLOTS } else { 0 }
if ($slotsWanted -gt 0) {
  $i = [array]::IndexOf($flags, '--max-running')
  if ($i -ge 0 -and $i + 1 -lt $flags.Count) { $flags[$i + 1] = "$slotsWanted" } else { $flags += @('--max-running', "$slotsWanted") }
}

# cuBLAS 13 DLLs Basalt needs: LM Studio / Bionic ships them with its CUDA 13 engine
$vendor = Join-Path $env:USERPROFILE '.lmstudio\extensions\backends\vendor\win-llama-cuda13-vendor-v1'
if (Test-Path -LiteralPath $vendor) { $env:PATH = "$vendor;$env:PATH" } else { Write-Host "[basalt] $vendor not found: if basalt doctor reports missing cublas DLLs, install the CUDA 13 runtime in Bionic first." }
Set-Location -LiteralPath $root
if (-not (Test-Path '.venv')) { uv sync }          # one-time: Python packages for the server, inside this folder
.\bin\basalt.exe doctor
$sargs = @('serve', $Model, '--host', '127.0.0.1', '--port', "$Port") + $flags + @($Extra)
Write-Host ('[basalt] basalt.exe ' + ($sargs -join ' '))

Remove-Item $switch -ErrorAction SilentlyContinue      # a file a crashed earlier run left behind
$p = $null
try {
  $p = Start-Process -FilePath '.\bin\basalt.exe' -ArgumentList $sargs -PassThru -NoNewWindow
  $null = $p.Handle   # keeps the exit code readable
  $up = $false
  while (-not $p.HasExited) {
    if (-not $up) {
      try {
        $h = Invoke-RestMethod "http://127.0.0.1:$Port/health" -TimeoutSec 2
        if ($h.loaded -eq $true) {
          $lines = @('# kit: use this Basalt for helper agents while this file exists. Written by start-basalt-laptop.ps1, deleted when Basalt exits.', "$Port")
          if ($env:KIT_BASALT_LEAD -eq 'other') { $lines += 'lead=other' }
          Set-Content -Path $switch -Value $lines -Encoding ASCII
          $up = $true
          Write-Host "[kit] Basalt is loaded: $switch created, kit's helper agents use this server now"
        }
      } catch { }   # still starting: /health is not up yet
    }
    [void]$p.WaitForExit(2000)
  }
  Write-Host "[kit] Basalt exited with code $($p.ExitCode)"
} finally {
  Remove-Item $switch -ErrorAction SilentlyContinue
  if ($p -and -not $p.HasExited) {
    if (-not $p.WaitForExit(15000)) { Stop-Process -Id $p.Id -Force }
  }
  Write-Host "[kit] switch file removed: helper agents are back on Bionic's server"
}
