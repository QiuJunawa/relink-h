$ErrorActionPreference = 'Continue'
$log = 'D:\relink-h-work\build-appleskin-bridge.log'
$env:CARGO_HOME = 'D:\rust\cargo'
$env:RUSTUP_HOME = 'D:\rust\rustup'
$env:Path = "D:\rust\cargo\bin;$env:Path"
$env:CARGO_BUILD_JOBS = '3'
$env:CARGO_INCREMENTAL = '0'
$env:RUSTC_BOOTSTRAP = '1'
$env:RUSTFLAGS = '-Zthreads=8 -C link-arg=/MAP:D:\relink-h-work\relink-dist\horizon-baseline.map -C link-arg=/MAPINFO:EXPORTS -C link-arg=/DEBUG -C link-arg=/PDB:D:\relink-h-work\relink-dist\horizon-baseline.pdb'
$env:CARGO_TERM_COLOR = 'never'
Set-Location 'D:\relink-h-work\hz-latest'
$sw = [Diagnostics.Stopwatch]::StartNew()
& cargo build --locked --profile fast -p horizon-official --bin horizon-official *> $log
$code = $LASTEXITCODE
"EXIT=$code ELAPSED=$([int]$sw.Elapsed.TotalSeconds)s" | Add-Content -LiteralPath $log
if ($code -eq 0) {
    Copy-Item -LiteralPath 'D:\relink-h-work\hz-latest\target\fast\horizon-official.exe' -Destination 'D:\relink-h-work\relink-dist\horizon-baseline.exe' -Force
    "COPIED" | Add-Content -LiteralPath $log
}