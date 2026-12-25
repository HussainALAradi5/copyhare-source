# Runs `npm run release` with the owner's key (copyhare-docs: operations/release.md). Asks for the password without
# showing it; key and password stay in this process and are gone when it ends.
#   powershell -ExecutionPolicy Bypass -File tools\release.ps1 -Key <file> -Notes <notes.md>
param(
  [Parameter(Mandatory)][string]$Key,
  [Parameter(Mandatory)][string]$Notes,
  # For the update test: what `release.mjs` takes with --version.
  [string[]]$Test = @()
)
$ErrorActionPreference = 'Stop'
foreach ($file in $Key, $Notes) { if (-not (Test-Path -LiteralPath $file -PathType Leaf)) { Write-Host "Not found: $file"; exit 1 } }
if ($Key -like '*.pub') { Write-Host 'This is the public half; name the file without .pub.'; exit 1 }
$Notes = (Resolve-Path -LiteralPath $Notes).Path
$env:TAURI_SIGNING_PRIVATE_KEY = (Resolve-Path -LiteralPath $Key).Path
if ($null -eq $env:TAURI_SIGNING_PRIVATE_KEY_PASSWORD) {
  $password = Read-Host 'Password of the key' -AsSecureString
  $env:TAURI_SIGNING_PRIVATE_KEY_PASSWORD = (New-Object Net.NetworkCredential('', $password)).Password
}
Set-Location (Split-Path $PSScriptRoot)
& node tools\release.mjs $Notes @Test
exit $LASTEXITCODE
