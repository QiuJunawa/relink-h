$ErrorActionPreference = 'Continue'
$root = 'D:\relink-h-work'
$hz = Join-Path $root 'hz-latest'
$dist = Join-Path $root 'relink-dist'
New-Item -ItemType Directory -Force -Path $dist | Out-Null
$log = Join-Path $root 'build-horizon.log'
$map = Join-Path $dist 'horizon-baseline.map'
$pdb = Join-Path $dist 'horizon-baseline.pdb'
function Log($m) { Add-Content -LiteralPath $log -Value ("[{0:HH:mm:ss}] {1}" -f (Get-Date), $m) }
Add-Content -LiteralPath $log -Value "==== start $(Get-Date -Format HH:mm:ss) ===="
$env:CARGO_HOME = 'D:\rust\cargo'
$env:RUSTUP_HOME = 'D:\rust\rustup'
$env:Path = "D:\rust\cargo\bin;$env:Path"
$env:CARGO_BUILD_JOBS = '3'
$env:CARGO_INCREMENTAL = '0'
$env:RUSTC_BOOTSTRAP = '1'
$env:RUSTFLAGS = "-Zthreads=8 -C link-arg=/MAP:$map -C link-arg=/MAPINFO:EXPORTS -C link-arg=/DEBUG -C link-arg=/PDB:$pdb"
$env:CARGO_TERM_COLOR = 'never'
$sw = [Diagnostics.Stopwatch]::StartNew()
Log "rustc $(& rustc --version 2>&1)"
Log "cargo build --locked --profile fast -p horizon-official --bin horizon-official"
Set-Location $hz
$script:n = 0
& cargo build --locked --profile fast -p horizon-official --bin horizon-official 2>&1 | ForEach-Object {
    $line = "$_"
    if ($line -match '^\s+Compiling\s+(\S+)\s') {
        $script:n++
        $mins = [int]($sw.Elapsed.TotalMinutes)
        "{0,4} | {1,3}m | {2}" -f $script:n, $mins, $Matches[1]
    } else {
        $line
    }
} | Tee-Object -FilePath $log -Append
$code = $LASTEXITCODE
Log "cargo exit $code after $([int]$sw.Elapsed.TotalMinutes) min, $($script:n) units in this run"
$exe = Join-Path $hz 'target\fast\horizon-official.exe'
if (Test-Path -LiteralPath $exe) {
    Copy-Item -LiteralPath $exe -Destination (Join-Path $dist 'horizon-baseline.exe') -Force
    Log "copied exe $((Get-Item (Join-Path $dist 'horizon-baseline.exe')).Length)"
}
Log "BUILD SCRIPT DONE exit=$code map=$(Test-Path $map) pdb=$(Test-Path $pdb)"