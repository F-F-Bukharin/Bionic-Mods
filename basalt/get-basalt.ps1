<#
.SYNOPSIS
  Puts the Basalt v0.10.0 engine (windows-x64) in place: %USERPROFILE%\.lmstudio\basalt\v0.10.0\basalt-v0.10.0-windows-x64\

.DESCRIPTION
  1. Uses the bundled basalt\dist\basalt-v0.10.0-windows-x64.zip if it is there; otherwise downloads the same asset from the
     GitHub release of jesdga95/basalt (tag v0.10.0).
  2. Checks the zip's size and SHA-256 against basalt\dist\release.json (the asset "basalt-v0.10.0-windows-x64.zip") and
     stops on any mismatch. The minisign signature file (release.json.minisig) is kept beside it; verify it with
     minisign and the public key from the Basalt repository if you want the full chain (this script does not).
  3. Unpacks into <LmsRoot>\basalt\v0.10.0\ . Nothing else is touched. It never starts Basalt.

  After it: basalt\start-basalt-laptop.ps1 (needs 'uv' for the one-time 'uv sync', see README).
#>
[CmdletBinding(SupportsShouldProcess = $true)]
param(
  [string]$LmsRoot = (Join-Path $env:USERPROFILE '.lmstudio'),
  [switch]$ForceDownload,
  [switch]$Force      # re-unpack over an existing v0.10.0 folder
)
$ErrorActionPreference = 'Stop'
$basalt = Join-Path $LmsRoot 'basalt'
$dist = Join-Path $basalt 'dist'
$relJson = Join-Path $dist 'release.json'
$assetName = 'basalt-v0.10.0-windows-x64.zip'
$zip = Join-Path $dist $assetName
$dest = Join-Path $basalt 'v0.10.0'
$url = "https://github.com/jesdga95/basalt/releases/download/v0.10.0/$assetName"

if (-not (Test-Path -LiteralPath $relJson)) { Write-Host "release.json not found at $relJson (install.ps1 puts it there)." -ForegroundColor Red; exit 1 }
$rel = Get-Content -LiteralPath $relJson -Raw | ConvertFrom-Json
$asset = $rel.assets | Where-Object { $_.name -eq $assetName } | Select-Object -First 1
if (-not $asset) { Write-Host "release.json has no asset $assetName" -ForegroundColor Red; exit 1 }
$want = ([string]$asset.sha256).ToLowerInvariant()
Write-Host "Expected: $assetName  $($asset.size) bytes  sha256 $want"

if ((Test-Path -LiteralPath (Join-Path $dest 'basalt-v0.10.0-windows-x64\bin\basalt.exe')) -and -not $Force) {
  Write-Host "Basalt v0.10.0 is already unpacked in $dest. Use -Force to unpack again."; exit 0
}

if (-not (Test-Path -LiteralPath $zip) -or $ForceDownload) {
  Write-Host "Downloading $url"
  if ($PSCmdlet.ShouldProcess($url, "download to $zip")) {
    New-Item -ItemType Directory -Force -Path $dist | Out-Null
    [Net.ServicePointManager]::SecurityProtocol = [Net.ServicePointManager]::SecurityProtocol -bor [Net.SecurityProtocolType]::Tls12
    $tmp = "$zip.part"
    try { Invoke-WebRequest -Uri $url -OutFile $tmp -UseBasicParsing } catch { if (Test-Path $tmp) { Remove-Item $tmp -Force }; throw }
    Move-Item -LiteralPath $tmp -Destination $zip -Force
  }
} else {
  Write-Host "Using the bundled zip: $zip"
}

if (Test-Path -LiteralPath $zip) {
  $len = (Get-Item -LiteralPath $zip).Length
  if ($len -ne [long]$asset.size) { Write-Host "SIZE MISMATCH: $len bytes, release.json says $($asset.size). Not unpacking." -ForegroundColor Red; exit 2 }
  # .NET hashing on purpose: under -WhatIf, Get-FileHash returns nothing
  $h = [System.Security.Cryptography.SHA256]::Create()
  $fs = [System.IO.File]::OpenRead($zip)
  try { $got = ([System.BitConverter]::ToString($h.ComputeHash($fs))).Replace('-', '').ToLowerInvariant() } finally { $fs.Dispose(); $h.Dispose() }
  if ($got -ne $want) { Write-Host "SHA-256 MISMATCH: got $got, release.json says $want. Not unpacking." -ForegroundColor Red; exit 2 }
  Write-Host 'SHA-256 matches release.json.'
  if ($PSCmdlet.ShouldProcess($dest, 'unpack')) {
    New-Item -ItemType Directory -Force -Path $dest | Out-Null
    Expand-Archive -LiteralPath $zip -DestinationPath $dest -Force
    Write-Host "Unpacked to $dest"
    Write-Host 'Next: install uv (https://docs.astral.sh/uv/) if you do not have it, then start with basalt\start-basalt-laptop.ps1 (it runs "uv sync" once).'
  }
}
