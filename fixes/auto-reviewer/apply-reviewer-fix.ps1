# Applies (or undoes) the Bionic auto-reviewer prompt fix.
#
#   .\apply-reviewer-fix.ps1            apply   (Bionic must be CLOSED, tray icon too)
#   .\apply-reviewer-fix.ps1 -Undo      put back the files exactly as they were before the fix
#   .\apply-reviewer-fix.ps1 -DryRun    only check and report, change nothing (works while Bionic runs)
#
# It swaps two files of Bionic's bundle for the .fixed copies next to this script:
#   main\app.js                 (the main process copy of the reviewer prompt)
#   renderer\main_window.js     (the UI copy of the same prompt)
# Each swap is a copy to a temp file beside the target, a hash check, then a rename (what kit's --patch-bionic does).
# It refuses to touch a file whose SHA-256 is not exactly the one the fix was built from, so a Bionic update
# (or anything else that changed the file) is never overwritten. Hashes live in hashes.json.
# Nothing here edits a model's system prompt, model.yaml or any setting.
# -Bundle <folder> points it at another copy of the bundle (main\app.js + renderer\main_window.js), e.g. to test it;
# Bionic does not need to be closed for that.
param(
    [switch]$Undo,
    [switch]$DryRun,
    [string]$Bundle = (Join-Path $env:LOCALAPPDATA 'Programs\Bionic\resources\app\.webpack-bionic')
)
$ErrorActionPreference = 'Stop'

$Here = Split-Path -Parent $MyInvocation.MyCommand.Path
$Files = @(
    @{ Name = 'app.js';         Live = (Join-Path $Bundle 'main\app.js') },
    @{ Name = 'main_window.js'; Live = (Join-Path $Bundle 'renderer\main_window.js') }
)
$Hashes = Get-Content -LiteralPath (Join-Path $Here 'hashes.json') -Raw | ConvertFrom-Json

function Get-Sha([string]$Path) { (Get-FileHash -LiteralPath $Path -Algorithm SHA256).Hash.ToLowerInvariant() }

$running = @()
if (-not $PSBoundParameters.ContainsKey('Bundle')) { $running = @(Get-Process -Name 'Bionic' -ErrorAction SilentlyContinue) }
if ($running.Count -gt 0) {
    if ($DryRun) { Write-Host "Bionic is running ($($running.Count) processes): fine for a dry run, but close it before applying." }
    else { throw "Bionic is running ($($running.Count) processes). Close it completely (tray icon too), then run this again." }
} else {
    Write-Host 'Bionic is not running.'
}

# 1. decide, for every file, what to do (before touching anything)
$plan = @()
foreach ($f in $Files) {
    $h = $Hashes.PSObject.Properties[$f.Name].Value
    $beforeCopy = Join-Path $Here ($f.Name + '.before')
    $fixedCopy  = Join-Path $Here ($f.Name + '.fixed')
    foreach ($p in @($f.Live, $beforeCopy, $fixedCopy)) { if (-not (Test-Path -LiteralPath $p)) { throw "Missing file: $p" } }
    if ((Get-Sha $beforeCopy) -ne $h.before_sha256) { throw "$($f.Name).before is not the file the fix was built from. Stop." }
    if ((Get-Sha $fixedCopy)  -ne $h.fixed_sha256)  { throw "$($f.Name).fixed does not match hashes.json. Stop." }
    $live = Get-Sha $f.Live
    if ($Undo) { $from = $h.fixed_sha256;  $to = $h.before_sha256; $source = $beforeCopy; $label = 'restore the pre-fix file' }
    else       { $from = $h.before_sha256; $to = $h.fixed_sha256;  $source = $fixedCopy;  $label = 'install the fixed file' }
    if ($live -eq $to) { $action = 'already-done' }
    elseif ($live -eq $from) { $action = 'swap' }
    else { throw "$($f.Live) is neither the pre-fix nor the fixed file (sha256 $live). Bionic was probably updated or the file changed: nothing was touched. Re-run kit --patch-bionic or ask Claude to rebuild the fix." }
    Write-Host ("{0,-16} {1}" -f $f.Name, $(if ($action -eq 'swap') { $label } else { 'already in that state, skipping' }))
    $plan += @{ File = $f; Action = $action; Source = $source; To = $to }
}
if ($DryRun) { Write-Host 'Dry run: nothing was changed.'; return }

# 2. do it: copy beside the target, check the hash, rename over it
foreach ($p in $plan) {
    if ($p.Action -ne 'swap') { continue }
    $tmp = $p.File.Live + '.reviewer-fix-tmp'
    Copy-Item -LiteralPath $p.Source -Destination $tmp -Force
    try {
        if ((Get-Sha $tmp) -ne $p.To) { throw "Copy of $($p.File.Name) is corrupt; live file left as it was." }
        Move-Item -LiteralPath $tmp -Destination $p.File.Live -Force
    } finally {
        if (Test-Path -LiteralPath $tmp) { Remove-Item -LiteralPath $tmp -Force }
    }
    if ((Get-Sha $p.File.Live) -ne $p.To) { throw "$($p.File.Name) does not have the expected hash after the swap. Run with -Undo." }
}
Write-Host $(if ($Undo) { 'Undone: the reviewer prompt is back to how it was before this fix. Start Bionic.' } else { 'Applied. Start Bionic; the next shell command in Auto Review mode uses the new reviewer prompt.' })
