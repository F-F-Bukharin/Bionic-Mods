# Points Bionic's agent "root model" (the model its own subagents get: session_control.create_session,
# generalSubagent) at the external entry "Qwen 4 Optimal-B" (the Basalt gate, 127.0.0.1:8080) instead of the
# llama.cpp "local/qwen-4-optimal". On 2026-12-19 the lead on Optimal-B created 4 subagent sessions twice
# (00:49 and 00:55); each got local/qwen-4-optimal and Bionic loaded the 28 GB llama.cpp Qwen beside Basalt.
#
# Run with Bionic CLOSED (it rewrites settings.json from memory on exit):
#   powershell -ExecutionPolicy Bypass -File apply-bionic-subagent-model.ps1            # root model -> Optimal-B
#   powershell -ExecutionPolicy Bypass -File apply-bionic-subagent-model.ps1 -Vision    # vision subagent too
#   powershell -ExecutionPolicy Bypass -File apply-bionic-subagent-model.ps1 -Revert    # both back to local/qwen-4-optimal
# -Vision: only if the Basalt model reads images; otherwise image questions fail (but nothing loads beside Basalt).
param([switch]$Vision, [switch]$Revert, [string]$External = 'Qwen 4 Optimal-B', [string]$Local = 'local/qwen-4-optimal')
$ErrorActionPreference = 'Stop'
$file = Join-Path $env:USERPROFILE '.lmstudio\apps\bionic\.internal\settings.json'
if (Get-Process Bionic -ErrorAction SilentlyContinue) { throw 'Bionic is running: close it first (it would overwrite this change).' }
if (-not (Test-Path $file)) { throw "not found: $file" }
$text = [IO.File]::ReadAllText($file)
$backup = "$file.before-subagent-model-" + (Get-Date -Format 'yyyyMMdd-HHmmss')
[IO.File]::WriteAllText($backup, $text, (New-Object Text.UTF8Encoding($false)))
$ext = '{ "type": "externalApi", "model": "' + $External + '" }'
$loc = '{ "type": "indexed", "indexedModelIdentifier": "' + $Local + '" }'
function Set-Spec([string]$t, [string]$key, [string]$value) {
    $rx = '("' + $key + '"\s*:\s*)(\{[^{}]*\}|null)'
    if ($t -notmatch $rx) { throw "$key not found in settings.json" }
    return [regex]::Replace($t, $rx, { param($m) $m.Groups[1].Value + $value }, 1)
}
if ($Revert) {
    $text = Set-Spec $text 'rootModelSpecifier' $loc
    $text = Set-Spec $text 'visionSubagentModelSpecifier' $loc
} else {
    $text = Set-Spec $text 'rootModelSpecifier' $ext
    if ($Vision) { $text = Set-Spec $text 'visionSubagentModelSpecifier' $ext }
}
$null = $text | ConvertFrom-Json   # still valid JSON, or stop before writing
[IO.File]::WriteAllText($file, $text, (New-Object Text.UTF8Encoding($false)))
Write-Output "updated $file (backup: $backup)"
Select-String -Path $file -Pattern 'rootModelSpecifier|visionSubagentModelSpecifier' -Context 0,3 | ForEach-Object { $_.Line; $_.Context.PostContext }
