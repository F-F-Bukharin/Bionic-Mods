# Basalt 0.9.0 vs 0.10.0 on Qwen-B, gate's production flags, ABAB order. Starts and stops only its own basalt.exe.
$base  = "C:\Users\Huntress\.lmstudio\basalt"
$model = "$base\models\Qwen4-35B-A3B-abliterated-NVFP4.basalt"
$M     = "C:\Users\Huntress\AppData\Local\Temp\claude\s\787220099962\scratchpad\mbench"
$log   = "$M\ab-010.log"
$port  = 8090
$env:PATH = "C:\Users\Huntress\.lmstudio\extensions\backends\vendor\win-llama-cuda13-vendor-v1;" + $env:PATH
$roots = @{ "v09" = "$base\v0.9.0\basalt-v0.9.0-windows-x64"; "v10" = "$base\v0.10.0\basalt-v0.10.0-windows-x64" }
$args0 = @("serve", $model, "--host", "127.0.0.1", "--port", "$port", "--max-context", "262144", "--max-running", "5",
           "--kv", "nvfp4", "--ple-io", "ram", "--temperature", "1", "--top-k", "20", "--top-p", "0.95", "--min-p", "0.01",
           "--presence-penalty", "0", "--repetition-penalty", "1", "--ram-reserve-mib", "3072", "--vram-reserve-mib", "700")
function Say($m) { $l = "{0} {1}" -f (Get-Date -Format "HH:mm:ss"), $m; Write-Host $l; Add-Content $log $l }

$i = 0
foreach ($v in @("v09", "v10", "v09", "v10")) {
  $i++
  $root = $roots[$v]
  Say "[$i] start $v"
  Set-Location $root
  $t0 = Get-Date
  $p = Start-Process -FilePath "$root\bin\basalt.exe" -ArgumentList $args0 -PassThru -NoNewWindow `
         -RedirectStandardOutput "$M\ab-$v-$i.out.log" -RedirectStandardError "$M\ab-$v-$i.err.log"
  $ok = $false
  while (((Get-Date) - $t0).TotalSeconds -lt 900 -and -not $p.HasExited) {
    try { if ((Invoke-RestMethod "http://127.0.0.1:$port/health" -TimeoutSec 2).loaded -eq $true) { $ok = $true; break } } catch {}
    Start-Sleep 3
  }
  if (-not $ok) { Say "[$i] $v not loaded (exited=$($p.HasExited) code=$($p.ExitCode))"; if (-not $p.HasExited) { Stop-Process -Id $p.Id -Force }; continue }
  Say ("[$i] $v loaded in {0:N0} s" -f ((Get-Date) - $t0).TotalSeconds)
  python "$M\basalt_bench.py" "Qwen-B-$v-r$i" --base "http://127.0.0.1:$port" --conc "1,2,4,5" --reps 3 --max-tokens 512 --prefill-tokens 8000 *>> $log
  Say "[$i] bench exit $LASTEXITCODE; stopping pid $($p.Id)"
  Stop-Process -Id $p.Id -Force
  $p.WaitForExit(60000) | Out-Null
  Start-Sleep 10
}
Say "ALL DONE"
