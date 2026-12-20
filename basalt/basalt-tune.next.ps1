# Basalt tuning run, started once by the user (replaces basalt-autorun.ps1). Waits for the model download and its
# SHA-256, then serves it local-only on 127.0.0.1:8080 once per line of basalt\configs.txt. That file is re-read
# before every config, so configs can be added while this runs. The benchmark agent measures each config and
# creates basalt\next.flag when done; the server is then stopped and the next config starts.
# Stop any time with Ctrl+C.  Log: basalt\autorun.log
#
# NEXT VERSION (basalt-tune.next.ps1): the same run, plus kit's switch file, kit-use-basalt.txt (this folder).
# It is created once the config's server says /health "loaded": true, deleted before the server is stopped, when it
# exits on its own, and when this script ends (Ctrl+C or an error: try/finally). While it exists kit sends its helper
# agents to this server and sizes them from its /props and /metrics. Written to a new file because basalt-tune.ps1
# was running a benchmark; to use it, stop that run, then:  Copy-Item basalt-tune.next.ps1 basalt-tune.ps1 -Force
# The lead chat is NOT on Basalt, so all slots go to helpers:  $env:KIT_BASALT_LEAD = "other"
$base  = "C:\Users\Huntress\.lmstudio\basalt"
$root  = "$base\v0.10.0\basalt-v0.10.0-windows-x64"
$model = "$base\models\Qwen4-35B-A3B-abliterated-NVFP4.basalt"
$want  = "75c5399dafda59944137ffc470882b0e9fb006957697ee32deadefb84ed36edf"
$log   = "$base\autorun.log"
$flag  = "$base\next.flag"
$list  = "$base\configs.txt"     # lines: name | extra flags   (# comments allowed)
$port  = 8080
$switch = "$base\kit-use-basalt.txt"
function Say($m) { $l = "{0} {1}" -f (Get-Date -Format "HH:mm:ss"), $m; Write-Host $l; Add-Content $log $l }
function Switch-On {
  $lines = @("# kit: use this Basalt for helper agents while this file exists. Written by basalt-tune.ps1, deleted when the server stops.", "$port")
  if ($env:KIT_BASALT_LEAD -eq "other") { $lines += "lead=other" }
  Set-Content -Path $switch -Value $lines -Encoding ASCII
  Say "kit switch file created ($switch)"
}
function Switch-Off {
  if (Test-Path $switch) { Remove-Item $switch -ErrorAction SilentlyContinue; Say "kit switch file removed" }
}

Say "waiting for the model download to finish"
$last = -1
while ($true) {
  $size = if (Test-Path $model) { (Get-Item $model).Length } else { 0 }
  if ($size -gt 34000000000 -and $size -eq $last) { break }
  $last = $size; Start-Sleep 30
}
Say "download complete ($size bytes), checking SHA-256"
$got = (Get-FileHash $model -Algorithm SHA256).Hash.ToLower()
if ($got -ne $want) { Say "SHA-256 MISMATCH ($got): not starting Basalt"; exit 1 }
Say "SHA-256 ok"

$env:PATH = "C:\Users\Huntress\.lmstudio\extensions\backends\vendor\win-llama-cuda13-vendor-v1;" + $env:PATH
Set-Location $root
if (-not (Test-Path ".venv")) { Say "uv sync"; uv sync *>> $log }
Say "basalt doctor"; .\bin\basalt.exe doctor *>> $log

Switch-Off     # a file left by a crashed earlier run
$done = @{}
$p = $null
try {
  while ($true) {
    $next = Get-Content $list -ErrorAction SilentlyContinue | Where-Object { $_ -match '\|' -and $_ -notmatch '^\s*#' } |
            ForEach-Object { $n, $e = $_ -split '\|', 2; [pscustomobject]@{ name = $n.Trim(); extra = $e.Trim() } } |
            Where-Object { -not $done.ContainsKey($_.name) } | Select-Object -First 1
    if (-not $next) { break }
    $done[$next.name] = 1
    Remove-Item $flag -ErrorAction SilentlyContinue
    $next.name | Set-Content "$base\current-config.txt"
    $sargs = @("serve", $model, "--host", "127.0.0.1", "--port", "$port") + @($next.extra -split '\s+' | Where-Object { $_ })
    Say "starting config $($next.name): basalt $($sargs -join ' ')"
    $p = Start-Process -FilePath ".\bin\basalt.exe" -ArgumentList $sargs -PassThru -NoNewWindow `
           -RedirectStandardOutput "$base\serve-$($next.name).out.log" -RedirectStandardError "$base\serve-$($next.name).err.log"
    $null = $p.Handle   # keeps the exit code readable
    $t0 = Get-Date
    $up = $false
    while (-not (Test-Path $flag) -and -not $p.HasExited -and ((Get-Date) - $t0).TotalMinutes -lt 30) {
      if (-not $up) {
        try {
          $h = Invoke-RestMethod "http://127.0.0.1:$port/health" -TimeoutSec 2
          if ($h.loaded -eq $true) { Switch-On; $up = $true }
        } catch { }   # still loading: /health is not up yet
      }
      Start-Sleep 5
    }
    if ($p.HasExited) { Say "config $($next.name): server exited with code $($p.ExitCode)" }
    elseif (Test-Path $flag) { Say "config $($next.name): benchmark done" }
    else { Say "config $($next.name): 30 min timeout" }
    Switch-Off     # before the server goes away: kit stops sending helpers to it
    if (-not $p.HasExited) { Stop-Process -Id $p.Id -Force; Start-Sleep 5 }
  }
  "done" | Set-Content "$base\current-config.txt"
  Say "all configs finished; Basalt stopped"
} finally {
  # Ctrl+C or an error: kit goes back to Bionic's server, and the server of the config that was running stops too
  Switch-Off
  if ($p -and -not $p.HasExited) {
    if (-not $p.WaitForExit(15000)) { Stop-Process -Id $p.Id -Force }
    Say "stopped: the server of the running config was stopped"
  }
}
