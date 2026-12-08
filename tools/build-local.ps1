param([string]$Output = "$env:USERPROFILE\Downloads\WacOS-Test")
$ErrorActionPreference = 'Stop'
$repo = Split-Path $PSScriptRoot -Parent
$Output = [IO.Path]::GetFullPath($Output)
$env:RUSTFLAGS = '-C target-feature=+crt-static'
$env:CARGO_PROFILE_DEV_PANIC = 'unwind'
if (-not $env:CARGO_TARGET_DIR) { $env:CARGO_TARGET_DIR = Join-Path $repo 'rust-teste\target' }
& cargo build --locked --manifest-path (Join-Path $repo 'rust-teste\Cargo.toml') -p wacos-shell -p wacos-ajustes -p wacos-calendario -p wacos-finder
if ($LASTEXITCODE) { throw 'Build failed' }
$bin = Join-Path $Output 'bin'
New-Item -ItemType Directory -Path $bin -Force | Out-Null
$installed = Join-Path $env:LOCALAPPDATA 'Programs\WacOS\bin'
if (Test-Path -LiteralPath $installed) {
    Get-ChildItem -LiteralPath $installed -File | Where-Object { $_.Extension -in '.exe','.dll','.txt' } | ForEach-Object {
        $target = Join-Path $bin $_.Name
        if (-not (Test-Path -LiteralPath $target)) { Copy-Item -LiteralPath $_.FullName -Destination $target }
    }
    $hooks = Join-Path $installed 'janelas'
    if (Test-Path -LiteralPath $hooks) { Copy-Item -LiteralPath $hooks -Destination $bin -Recurse -Force }
}
$backup = Join-Path $Output ('previous\' + (Get-Date -Format 'yyyyMMdd-HHmmss'))
foreach ($name in 'WacOSShell.exe','WacOSSettings.exe','WacOSCalendar.exe','WacOSFinder.exe') {
    $source = Join-Path $env:CARGO_TARGET_DIR "debug\$name"
    $target = Join-Path $bin $name
    if (Test-Path -LiteralPath $target) {
        if ((Get-FileHash -LiteralPath $target).Hash -eq (Get-FileHash -LiteralPath $source).Hash) { continue }
        New-Item -ItemType Directory -Path $backup -Force | Out-Null
        Move-Item -LiteralPath $target -Destination (Join-Path $backup $name)
    }
    Copy-Item -LiteralPath $source -Destination $target
}
Copy-Item -LiteralPath (Join-Path $PSScriptRoot 'WacOS-Test.cmd') -Destination (Join-Path $Output 'WacOS.cmd') -Force
Write-Output (Join-Path $Output 'WacOS.cmd')
