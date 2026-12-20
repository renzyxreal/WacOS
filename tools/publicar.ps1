# Publishes a new WacOS release on GitHub with the full package (programs, icons, SF fonts, macOS sounds and
# cursor), built on this PC: the fonts, sounds and cursor are not in the repository, so GitHub Actions can't build
# this package (it only checks that the code compiles).
#   1. next version = build-<highest build-N + 1>
#   2. builds the Rust edition with rust-teste\build-rust.ps1 -Unica -Versao build-N
#   3. tools\empacotar.ps1 -SemSistema -SemAjustes -Bin <rust bin> -> dist\WacOS-<date>.zip
#   4. git push, then creates a release with that zip as the latest
# Run it from a normal PowerShell of the user (it reads the installed fonts and the cursor in use).
param([string]$Notas = '', [string]$TagFixa = '')
$ErrorActionPreference = 'Stop'
$root = Split-Path $PSScriptRoot -Parent
Set-Location $root
$repo = 'renzyxreal/WacOS'
$log = Join-Path $root 'dist\publicar.log'
function L($s) { $s | Tee-Object -FilePath $log -Append | Write-Host }
New-Item -ItemType Directory -Force (Join-Path $root 'dist') | Out-Null
"" | Set-Content $log

# highest build-N + 1 (builds 1 to 16 were deleted on 20/11/2026 when the license changed)
$n = (@(gh release list -R $repo --limit 1000 --json tagName --jq '.[].tagName' | Where-Object { $_ -match '^build-(\d+)$' } | ForEach-Object { [int]($_ -replace '^build-', '') }) + @(17) | Measure-Object -Maximum).Maximum + 1
$tag = "build-$n"
if ($TagFixa) { $tag = $TagFixa }  # PowerShell is case-insensitive for variable names, so keep this name distinct from $tag
git push -q origin main 2>&1 | Out-Null
$sha = (git rev-parse HEAD).Trim()
L "version: $tag ($sha)"

$rt = Join-Path $root 'rust-teste'
if (-not (Test-Path (Join-Path $rt 'build-rust.ps1'))) { L 'ERROR: rust-teste\build-rust.ps1 not found'; exit 1 }
L "building the Rust edition ($tag)..."
# Cargo writes progress to stderr; 'Stop' would abort publishing halfway through.
$eap = $ErrorActionPreference; $ErrorActionPreference = 'Continue'
& powershell -NoProfile -ExecutionPolicy Bypass -File (Join-Path $rt 'build-rust.ps1') -Unica -Versao $tag *>&1 | ForEach-Object { L "$_" }
$code = $LASTEXITCODE; $ErrorActionPreference = $eap
if ($code -ne 0) { L 'ERROR: build-rust.ps1 -Unica failed'; exit 1 }
$binPacote = Join-Path $rt 'dist\WacOS-Unica\bin'
if (-not (Test-Path (Join-Path $binPacote 'WacOSShell.exe'))) { L 'ERROR: the Rust build did not produce WacOSShell.exe'; exit 1 }

$empArgs = @('-SemSistema', '-SemAjustes', '-Bin', $binPacote)
$eap = $ErrorActionPreference; $ErrorActionPreference = 'Continue'
& powershell -NoProfile -ExecutionPolicy Bypass -File (Join-Path $PSScriptRoot 'empacotar.ps1') @empArgs *>&1 | ForEach-Object { L "$_" }
$codeEmp = $LASTEXITCODE; $ErrorActionPreference = $eap
if ($codeEmp -ne 0) { L 'ERROR: empacotar.ps1 failed'; exit 1 }  # otherwise it would pick up the newest zip from another run
$zip = Get-ChildItem (Join-Path $root 'dist') -Filter 'WacOS-*.zip' | Sort-Object LastWriteTime -Descending | Select-Object -First 1
if (-not $zip) { L 'ERROR: package was not generated'; exit 1 }

if (-not $Notas) {
    $antes = gh release list -R $repo --limit 1 --json tagName --jq '.[0].tagName'
    $Notas = if ($antes) { (git log --pretty=format:'- %s' "$antes..HEAD") -join "`n" } else { '- New version' }
}
$nf = Join-Path $root 'dist\notas.md'
Set-Content -Encoding utf8 $nf $Notas
$assets = @($zip.FullName)
# AuthUX (experimental, GPL-3.0): its source tarball goes with any release that carries the DLL (license requirement).
# Use .tar.gz, not .zip: the updater downloads the first .zip asset and would pick the source instead of the package.
$fonteAuthUX = Get-ChildItem @((Join-Path $env:USERPROFILE 'Documents\AuthUX'), (Join-Path ([Environment]::GetFolderPath('MyDocuments')) 'AuthUX')) -Filter 'AuthUX-source*.tar.gz' -ErrorAction SilentlyContinue | Sort-Object LastWriteTime -Descending | Select-Object -First 1
if ($fonteAuthUX) { $assets += $fonteAuthUX.FullName; L "AuthUX: source attached ($($fonteAuthUX.Name))" }
elseif (Test-Path (Join-Path $root 'dist\WacOS\tools\authux')) { L 'ERROR: package includes AuthUX but the source tarball (GPL-3.0) is missing'; exit 1 }
gh release create $tag @assets -R $repo --target $sha --title "WacOS $tag" --notes-file $nf --latest 2>&1 | ForEach-Object { L "$_" }
L "published: $tag ($([math]::Round($zip.Length / 1MB)) MB)"
