# build-baseline.ps1 - build a slot-instrumented Horizon baseline + symbol map/PDB on Windows.
#
# Run from anywhere:
#   powershell -ExecutionPolicy Bypass -File baseline\build-baseline.ps1 `
#       -HorizonDir D:\src\horizon -OutDir D:\relink-dist
#
# The Horizon source tree must already contain the relink-site injection described in
# baseline\windows-build.md (relink-site dependency + define_site! slots). This script only
# builds, archives the map/PDB and verifies that relink-h can find the slots.
#
# Tested on: PowerShell 5.1+ / PowerShell 7 (Windows 10/11). Memory notes: see windows-build.md.

param(
    [string]$HorizonDir = "",
    [string]$OutDir = "",
    [string]$Commit = "aa3b2806e9b0b857774d1360fae760c90649a315",
    [string]$Profile = "fast",
    [int]$Jobs = 1,
    [switch]$SkipBuild,
    [switch]$AllowMissingSlots
)

$ErrorActionPreference = "Stop"

function Fail([string]$msg) {
    Write-Host ""
    Write-Host "[FAIL] $msg" -ForegroundColor Red
    exit 1
}
function Step([string]$msg) {
    Write-Host ""
    Write-Host "=== $msg ===" -ForegroundColor Cyan
}

$RelinkRoot = Split-Path -Parent $PSScriptRoot
if (-not $HorizonDir) { $HorizonDir = Join-Path (Split-Path -Parent $RelinkRoot) "horizon" }
if (-not $OutDir) { $OutDir = Join-Path (Split-Path -Parent $RelinkRoot) "relink-dist" }
$HorizonDir = [System.IO.Path]::GetFullPath($HorizonDir)
$OutDir = [System.IO.Path]::GetFullPath($OutDir)

# ---------------------------------------------------------------------------------------------
Step "1. Toolchain check"
foreach ($tool in @("git", "cargo", "rustc")) {
    $cmd = Get-Command $tool -ErrorAction SilentlyContinue
    if (-not $cmd) { Fail "$tool not found in PATH" }
}
$rustcVersion = (& rustc --version) -join " "
Write-Host "  rustc: $rustcVersion"
Write-Host "  cargo: $((& cargo --version) -join ' ')"
if ($rustcVersion -notmatch "windows-msvc") {
    Fail "the active Rust toolchain is not the MSVC one ($rustcVersion). Run 'rustup default stable-x86_64-pc-windows-msvc' (Relink-H needs MSVC-style COFF objects and a PDB-producing link.exe)."
}
if ($Profile -ne "fast" -and $Profile -ne "release") {
    Write-Host "  note: profile '$Profile' is not `fast`/`release`; using it as given." -ForegroundColor Yellow
}

# ---------------------------------------------------------------------------------------------
Step "2. Horizon source tree"
if (-not (Test-Path (Join-Path $HorizonDir ".git"))) {
    if (Test-Path $HorizonDir) { Fail "$HorizonDir exists but is not a git clone" }
    Write-Host "  cloning horizon-rust/horizon (blobless) into $HorizonDir ..."
    & git clone --filter=blob:none https://github.com/horizon-rust/horizon.git $HorizonDir
    if ($LASTEXITCODE -ne 0) { Fail "git clone failed" }
}
$head = (& git -C $HorizonDir rev-parse HEAD).Trim()
if ($head -ne $Commit) {
    Write-Host "  checking out pinned commit $Commit ..."
    & git -C $HorizonDir fetch --depth 1 origin $Commit
    if ($LASTEXITCODE -ne 0) { & git -C $HorizonDir fetch origin $Commit }
    & git -C $HorizonDir checkout --detach $Commit
    if ($LASTEXITCODE -ne 0) { Fail "cannot check out $Commit" }
    $head = (& git -C $HorizonDir rev-parse HEAD).Trim()
}
Write-Host "  HEAD = $head"

# ---------------------------------------------------------------------------------------------
Step "3. Check relink-site injection"
$officialCargo = Join-Path $HorizonDir "crates\horizon-official\Cargo.toml"
if (-not (Test-Path $officialCargo)) { Fail "missing $officialCargo - unexpected Horizon layout" }
$injected = $false
foreach ($f in @($officialCargo, (Join-Path $HorizonDir "crates\horizon-official\src\main.rs"))) {
    if ((Test-Path $f) -and (Select-String -Path $f -Pattern "relink-site|relink_site|define_site!" -Quiet)) { $injected = $true }
}
if (-not $injected) {
    if ($AllowMissingSlots) {
        Write-Host "  WARNING: no relink-site injection found; building an uninstrumented baseline anyway (-AllowMissingSlots)" -ForegroundColor Yellow
    } else {
        Fail @"
The Horizon tree has no relink-site injection yet.
Follow baseline\windows-build.md section '3. Inject relink-site' first:
  - add  relink-site = { path = "<relink-h>\crates\relink-site" }  to crates\horizon-official\Cargo.toml
  - declare at least one slot with relink_site::define_site! and call it
  (or pass -AllowMissingSlots to build an uninstrumented baseline anyway)
"@
    }
} else { Write-Host "  relink-site references found" }

# ---------------------------------------------------------------------------------------------
Step "4. Build relink-h.exe (if needed)"
$RelinkExe = Join-Path $RelinkRoot "target\release\relink-h.exe"
if (-not (Test-Path $RelinkExe)) {
    Push-Location $RelinkRoot
    try {
        & cargo build --release -p relink-h
        if ($LASTEXITCODE -ne 0) { Fail "building relink-h failed" }
    } finally { Pop-Location }
}
Write-Host "  relink-h: $RelinkExe"

# ---------------------------------------------------------------------------------------------
if (-not (Test-Path $OutDir)) { New-Item -ItemType Directory -Path $OutDir | Out-Null }
$SymbolsDir = Join-Path $OutDir "symbols"
if (-not (Test-Path $SymbolsDir)) { New-Item -ItemType Directory -Path $SymbolsDir | Out-Null }
$MapPath = Join-Path $OutDir "horizon-baseline.map"
$PdbPath = Join-Path $OutDir "horizon-baseline.pdb"
$BaselineExe = Join-Path $OutDir "horizon-baseline.exe"

if (-not $SkipBuild) {
    Step "5. cargo build (profile=$Profile, jobs=$Jobs)"
    Write-Host "  Tip: watch Task Manager -> Performance -> Memory -> 'Committed' peak."
    Write-Host "  Tip: make sure the page file is 16-32 GB on an SSD before the first build."
    $env:CARGO_BUILD_JOBS = "$Jobs"
    $env:CARGO_INCREMENTAL = "0"
    # /MAP -> symbol map consumed by relink-h; /DEBUG + /PDB -> PDB archive (offline symbol index).
    # MSVC link.exe accepts /OPT:REF by default; slots are referenced by calls so they survive.
    $env:RUSTFLAGS = "-C link-arg=/MAP:$MapPath -C link-arg=/MAPINFO:EXPORTS -C link-arg=/DEBUG -C link-arg=/PDB:$PdbPath"
    Push-Location $HorizonDir
    try {
        & cargo build --locked --profile $Profile -p horizon-official --bin horizon-official
        $code = $LASTEXITCODE
    } finally { Pop-Location }
    if ($code -ne 0) {
        Fail @"
cargo build failed (exit $code).
If it was killed / out of memory: confirm the page file is active (16-32 GB), close other apps,
keep CARGO_BUILD_JOBS=1, and retry (cargo resumes from cached crates). For the release profile you
can also try: `$env:CARGO_PROFILE_RELEASE_LTO='off'; `$env:CARGO_PROFILE_RELEASE_CODEGEN_UNITS='16'
"@
    }
    $BuiltExe = Join-Path $HorizonDir "target\$Profile\horizon-official.exe"
    if (-not (Test-Path $BuiltExe)) { Fail "expected build output not found: $BuiltExe" }
    Copy-Item $BuiltExe $BaselineExe -Force
    Write-Host "  copied $BuiltExe -> $BaselineExe"
    if (Test-Path $MapPath) { Copy-Item $MapPath (Join-Path $SymbolsDir "horizon-baseline.map") -Force }
    if (Test-Path $PdbPath) { Copy-Item $PdbPath (Join-Path $SymbolsDir "horizon-baseline.pdb") -Force }
} else {
    Step "5. -SkipBuild: reusing $BaselineExe"
    if (-not (Test-Path $BaselineExe)) { Fail "-SkipBuild given but $BaselineExe does not exist" }
}
if (-not (Test-Path $MapPath)) {
    Write-Host "  WARNING: map file $MapPath missing; relink-h build will need --map or fail on baseline symbols." -ForegroundColor Yellow
}

# ---------------------------------------------------------------------------------------------
Step "6. Verify with relink-h"
& $RelinkExe doctor --baseline $BaselineExe --map $MapPath
if ($LASTEXITCODE -ne 0) { Write-Host "  (doctor returned $LASTEXITCODE)" -ForegroundColor Yellow }
$sitesOut = (& $RelinkExe sites $BaselineExe) -join "`n"
Write-Host $sitesOut
if ($LASTEXITCODE -ne 0) { Fail "relink-h sites failed" }
if ($sitesOut -notmatch "slot\(s\) in") { Fail "unexpected 'sites' output" }
$slotCount = 0
if ($sitesOut -match "(\d+) slot\(s\) in") { $slotCount = [int]$Matches[1] }
if ($slotCount -eq 0 -and -not $AllowMissingSlots) {
    Fail "the baseline contains no relink slots: extend the injection so a define_site! record is linked in and referenced."
}

# ---------------------------------------------------------------------------------------------
Step "7. Done"
Write-Host "  baseline : $BaselineExe"
Write-Host "  map      : $MapPath"
Write-Host "  pdb      : $PdbPath"
Write-Host "  slots    : $slotCount"
Write-Host ""
Write-Host "Next steps:"
Write-Host "  $RelinkExe doctor --baseline `"$BaselineExe`" --map `"$MapPath`""
Write-Host "  $RelinkExe build --baseline `"$BaselineExe`" --map `"$MapPath`" --mod <mod dir> --out <mod>.hpatch --apply-out `"$OutDir\horizon-moded.exe`" --verify"
Write-Host "  copy horizon-moded.exe next to the original game files (dxcompiler.dll, mods\, ...) and start it."
Write-Host ""
Write-Host "Remember: mod changes do NOT require rebuilding Horizon again - only 'relink-h build' (seconds)."