# Basalt tuning run, started once by the user (replaces basalt-autorun.ps1). Waits for the model download and its
# SHA-256, then serves it local-only on 127.0.0.1:8080 once per line of basalt\configs.txt. That file is re-read
# before every config, so configs can be added while this runs. The benchmark agent measures each config and
# creates basalt\next.flag when done; the server is then stopped and the next config starts.
# Stop any time with Ctrl+C.  Log: basalt\autorun.log
$base  = "C:\Users\Huntress\.lmstudio\basalt"
$root  = "$base\v0.10.0\basalt-v0.10.0-windows-x64"
$model = "$base\models\Qwen4-35B-A3B-abliterated-NVFP4.basalt"
$want  = "75c5399dafda59944137ffc470882b0e9fb006957697ee32deadefb84ed36edf"
$log   = "$base\autorun.log"
$flag  = "$base\next.flag"
$list  = "$base\configs.txt"     # lines: name | extra flags   (# comments allowed)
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

$done = @{}
while ($true) {
  $next = Get-Content $list -ErrorAction SilentlyContinue | Where-Object { $_ -match '\|' -and $_ -notmatch '^\s*#' } |
          ForEach-Object { $n, $e = $_ -split '\|', 2; [pscustomobject]@{ name = $n.Trim(); extra = $e.Trim() } } |
          Where-Object { -not $done.ContainsKey($_.name) } | Select-Object -First 1
  if (-not $next) { break }
  $done[$next.name] = 1
  Remove-Item $flag -ErrorAction SilentlyContinue
  $next.name | Set-Content "$base\current-config.txt"
  $sargs = @("serve", $model, "--host", "127.0.0.1", "--port", "8080") + @($next.extra -split '\s+' | Where-Object { $_ })
  Say "starting config $($next.name): basalt $($sargs -join ' ')"
  $p = Start-Process -FilePath ".\bin\basalt.exe" -ArgumentList $sargs -PassThru -NoNewWindow `
         -RedirectStandardOutput "$base\serve-$($next.name).out.log" -RedirectStandardError "$base\serve-$($next.name).err.log"
  $t0 = Get-Date
  while (-not (Test-Path $flag) -and -not $p.HasExited -and ((Get-Date) - $t0).TotalMinutes -lt 30) { Start-Sleep 5 }
  if ($p.HasExited) { Say "config $($next.name): server exited with code $($p.ExitCode)" }
  elseif (Test-Path $flag) { Say "config $($next.name): benchmark done" }
  else { Say "config $($next.name): 30 min timeout" }
  if (-not $p.HasExited) { Stop-Process -Id $p.Id -Force; Start-Sleep 5 }
}
"done" | Set-Content "$base\current-config.txt"
Say "all configs finished; Basalt stopped"
