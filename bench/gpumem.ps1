param([int]$ProcId, [string]$Out, [int]$Every = 10)
# Logs "epoch,shared_mib,dedicated_mib" for one process (Windows GPU Process Memory counters) until the process exits.
while (Get-Process -Id $ProcId -ErrorAction SilentlyContinue) {
    $shared = 0.0; $dedicated = 0.0
    try {
        $s = (Get-Counter -Counter '\GPU Process Memory(*)\Shared Usage', '\GPU Process Memory(*)\Dedicated Usage' -ErrorAction Stop).CounterSamples |
            Where-Object { $_.InstanceName -like "pid_${ProcId}_*" }
        foreach ($x in $s) {
            if ($x.Path -like '*shared usage') { $shared += $x.CookedValue } else { $dedicated += $x.CookedValue }
        }
    } catch { }
    "$([int][double]::Parse((Get-Date -UFormat %s))),$([int]($shared / 1MB)),$([int]($dedicated / 1MB))" | Add-Content -Path $Out
    Start-Sleep -Seconds $Every
}
