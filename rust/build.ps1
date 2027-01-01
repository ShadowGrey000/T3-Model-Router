[CmdletBinding()]
param([switch]$Offline, [switch]$ReleaseOnly)
$ErrorActionPreference = 'Stop'
Push-Location $PSScriptRoot
try {
    $cargoArgs = @('--locked')
    if ($Offline) { $cargoArgs += '--offline' }
    cargo test @cargoArgs
    if ($LASTEXITCODE) { throw 'Tests failed' }
    if ((rustc -vV) -notcontains 'host: x86_64-pc-windows-msvc') { throw 'Use the Windows x64 MSVC Rust toolchain' }
    $previous = $env:CARGO_ENCODED_RUSTFLAGS
    try {
        $root = Split-Path -Parent $PSScriptRoot
        $env:CARGO_ENCODED_RUSTFLAGS = @("--remap-path-prefix=$env:USERPROFILE=/user","--remap-path-prefix=$root=/source",
            # Without this, a PC needs the Visual C++ runtime installed.
            '-Ctarget-feature=+crt-static') -join [char]31
        cargo build --release --bins --target-dir target/public @cargoArgs
        if ($LASTEXITCODE) { throw 'Release build failed' }
    } finally { $env:CARGO_ENCODED_RUSTFLAGS = $previous }

    $bin = Join-Path $PSScriptRoot 'target\public\release'
    $names = 'Router.exe','RouterMcp.exe','RouterCli.exe','Preview.exe'
    & "$root\scripts\package.ps1" -Bin $bin -Names $names
    if ($ReleaseOnly) { return }
    $dist = Join-Path $PSScriptRoot 'dist'
    New-Item -ItemType Directory -Path $dist -Force | Out-Null
    foreach ($name in $names) {
        $src = Join-Path $bin $name
        $dst = Join-Path $dist $name
        if (!(Test-Path -LiteralPath $dst) -or (Get-FileHash $dst).Hash -ne (Get-FileHash $src).Hash) {
            if (Test-Path -LiteralPath $dst) {
                $tmp = Join-Path $dist ($name + '.' + [guid]::NewGuid())
                Copy-Item -LiteralPath $src -Destination $tmp
                [IO.File]::Replace($tmp,$dst,($tmp+'.bak'))
                Remove-Item -LiteralPath ($tmp+'.bak') -ErrorAction SilentlyContinue
            } else { Copy-Item -LiteralPath $src -Destination $dst }
        }
    }
} finally { Pop-Location }
