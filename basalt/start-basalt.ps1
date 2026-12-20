# Starts Basalt v0.10.0 (was v0.9.0 until 2026-12-20; rollback: set $root back to v0.9.0 and clear KIT_BASALT_ROOT) with SC117's abliterated Qwen4-35B-A3B NVFP4 pack, local only (127.0.0.1:8080).
# Run it yourself from PowerShell:  & "C:\Users\Huntress\.lmstudio\basalt\start-basalt.ps1"
# Extra flags pass through, e.g. no drafter:  & "...\start-basalt.ps1" --spec 0
# Slots (--max-running), default 5:       $env:KIT_BASALT_SLOTS = 16
# KV cache, default nvfp4 (int8 = trusty): $env:KIT_BASALT_KV = "int8"
# The lead chat is NOT on Basalt, so all slots go to kit's helper agents (default: the lead keeps one slot):
#                                          $env:KIT_BASALT_LEAD = "other"
# Stop it with Ctrl+C in its window. Bionic should have no model loaded while it runs (both need the GPU).
#
# kit's switch file, kit-use-basalt.txt (this folder): created here once /health says the model is loaded, deleted when
# Basalt exits (Ctrl+C included). While it exists kit sends its helper agents to this server and sizes them from its
# /props (slots, context) and /metrics (KV pool). If a crash leaves it behind and Basalt does not answer, kit falls
# back to Bionic's own server by itself.
#
# -Port <n> (default 8080) is this Basalt's port: its --port, the /health poll and the port the switch file names.
# If kit's gate (kit --basalt) answers on its port (KIT_BASALT_PORT, default 8080), this script only asks the gate to
# start its Basalt (POST /gate/start) and exits: no second basalt.exe, and the gate's switch file is left alone.
$base   = "C:\Users\Huntress\.lmstudio\basalt"
$root   = "$base\v0.10.0\basalt-v0.10.0-windows-x64"
$model  = "$base\models\Qwen4-35B-A3B-abliterated-NVFP4.basalt"
$switch = "$base\kit-use-basalt.txt"
# -Port is taken out of the arguments by hand: a param() block would bind a pass-through value such as the 0 of
# "--spec 0" to it by position
$port = 8080
$pass = @()
for ($i = 0; $i -lt $args.Count; $i++) {
  if ("$($args[$i])" -ieq "-Port" -and $i + 1 -lt $args.Count) { $port = [int]$args[$i + 1]; $i++ } else { $pass += $args[$i] }
}
$gatePort = if ($env:KIT_BASALT_PORT) { [int]$env:KIT_BASALT_PORT } else { 8080 }
$gate = $null
try { $gate = Invoke-RestMethod "http://127.0.0.1:$gatePort/gate/status" -TimeoutSec 2 } catch { }
if ($gate -and $gate.phase) {
  Write-Host "[kit] the Basalt gate runs on port $gatePort (Basalt $($gate.phase)): asking it to start Basalt instead of starting a second one"
  try {
    $s = Invoke-RestMethod "http://127.0.0.1:$gatePort/gate/start" -Method Post -ContentType "application/json" -Body "{}" -TimeoutSec 300
    Write-Host "[kit] Basalt is $($s.phase) behind the gate (http://127.0.0.1:$gatePort/v1); it stops by itself when idle, or POST /gate/stop"
  } catch {
    Write-Host "[kit] the gate couldn't start Basalt: $($_.ErrorDetails.Message)$($_.Exception.Message)"
  }
  return
}
$slots  = if ($env:KIT_BASALT_SLOTS) { [int]$env:KIT_BASALT_SLOTS } else { 5 }   # 2026-12-19: 20 peaked short-context; 10 then 5 (lead + 4) after RAM ran out in a real swarm
$kv     = if ($env:KIT_BASALT_KV) { $env:KIT_BASALT_KV } else { "nvfp4" }               # nvfp4 = int8 on hard recall, +7% speed
# cuBLAS 13 DLLs Basalt needs: LM Studio already ships them with its CUDA 13 engine
$env:PATH = "C:\Users\Huntress\.lmstudio\extensions\backends\vendor\win-llama-cuda13-vendor-v1;" + $env:PATH
Set-Location $root
if (-not (Test-Path ".venv")) { uv sync }          # one-time: Python packages for the server, inside this folder
.\bin\basalt.exe doctor
# Sampling defaults copied from Qwen 4 Optimal's model.yaml (Bionic sends no sampling for external models; a request's own values still win)
$sampling = @("--temperature", "1", "--top-k", "20", "--top-p", "0.95", "--min-p", "0.01", "--presence-penalty", "0", "--repetition-penalty", "1")
$sargs = @("serve", $model, "--host", "127.0.0.1", "--port", "$port", "--max-context", "262144", "--max-running", "$slots", "--kv", $kv, "--ple-io", "ram") + $sampling + $pass

# the file a crashed earlier run left behind would send kit's helpers to a server that is not there yet
Remove-Item $switch -ErrorAction SilentlyContinue
$p = $null
try {
  $p = Start-Process -FilePath ".\bin\basalt.exe" -ArgumentList $sargs -PassThru -NoNewWindow
  $null = $p.Handle   # keeps the exit code readable
  $up = $false
  while (-not $p.HasExited) {
    if (-not $up) {
      try {
        $h = Invoke-RestMethod "http://127.0.0.1:$port/health" -TimeoutSec 2
        if ($h.loaded -eq $true) {
          $lines = @("# kit: use this Basalt for helper agents while this file exists. Written by start-basalt.ps1, deleted when Basalt exits.", "$port")
          if ($env:KIT_BASALT_LEAD -eq "other") { $lines += "lead=other" }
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
  # normal exit, Ctrl+C or an error: kit goes back to Bionic's server
  Remove-Item $switch -ErrorAction SilentlyContinue
  if ($p -and -not $p.HasExited) {
    # Ctrl+C reaches Basalt too: give it time to free the GPU before forcing it
    if (-not $p.WaitForExit(15000)) { Stop-Process -Id $p.Id -Force }
  }
  Write-Host "[kit] switch file removed: helper agents are back on Bionic's server"
}
