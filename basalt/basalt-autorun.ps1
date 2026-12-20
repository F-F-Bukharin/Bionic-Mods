# Basalt test run, started once by the user. It waits for the model download to finish and pass its
# SHA-256, then serves it local-only on 127.0.0.1:8080 once per config below. The benchmark agent measures each
# config and creates basalt\next.flag when done; the server is then stopped and the next config starts.
# Stop everything any time with Ctrl+C in this window.  Log: basalt\autorun.log
$base  = "C:\Users\Huntress\.lmstudio\basalt"
$root  = "$base\v0.10.0\basalt-v0.10.0-windows-x64"
$model = "$base\models\Qwen4-35B-A3B-abliterated-NVFP4.basalt"
$want  = "75c5399dafda59944137ffc470882b0e9fb006957697ee32deadefb84ed36edf"
$log   = "$base\autorun.log"
$flag  = "$base\next.flag"
$configs = @(
  @{ name = "dflash2-default"; extra = @() },
  @{ name = "no-drafter";      extra = @("--spec", "0") }
)
function Say($m) { $l = "{0} {1}" -f (Get-Date -Format "HH:mm:ss"), $m; Write-Host $l; Add-Content $log $l }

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

foreach ($c in $configs) {
  Remove-Item $flag -ErrorAction SilentlyContinue
  "$($c.name)" | Set-Content "$base\current-config.txt"
  $sargs = @("serve", $model, "--host", "127.0.0.1", "--port", "8080", "--max-context", "131072",
            "--max-running", "8", "--kv", "int8", "--ple-io", "ram") + $c.extra
  Say "starting config $($c.name): basalt $($sargs -join ' ')"
  $p = Start-Process -FilePath ".\bin\basalt.exe" -ArgumentList $sargs -PassThru -NoNewWindow `
         -RedirectStandardOutput "$base\serve-$($c.name).out.log" -RedirectStandardError "$base\serve-$($c.name).err.log"
  $t0 = Get-Date
  while (-not (Test-Path $flag) -and -not $p.HasExited -and ((Get-Date) - $t0).TotalMinutes -lt 40) { Start-Sleep 5 }
  if ($p.HasExited) { Say "config $($c.name): server exited with code $($p.ExitCode)" }
  elseif (Test-Path $flag) { Say "config $($c.name): benchmark done" }
  else { Say "config $($c.name): 40 min timeout" }
  if (-not $p.HasExited) { Stop-Process -Id $p.Id -Force; Start-Sleep 5 }
}
"done" | Set-Content "$base\current-config.txt"
Say "all configs finished; Basalt stopped"
