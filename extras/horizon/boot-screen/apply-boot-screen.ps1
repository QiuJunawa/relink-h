param(
    [string]$Hz = 'D:\relink-h-work\hz-latest',
    [string]$Bridge = '',
    [string]$RelinkHMain = 'D:\relink-h-new\relink-h\crates\relink-h\src\main.rs',
    [switch]$SkipRelinkH
)
$ErrorActionPreference = 'Stop'
$here = Split-Path -Parent $MyInvocation.MyCommand.Path
if (-not $Bridge) { $Bridge = Join-Path $Hz 'extras\mods\relink-bridge' }

function Copy-Tracked([string]$src, [string]$dst) {
    $dir = Split-Path -Parent $dst
    if ($dir) { New-Item -ItemType Directory -Force -Path $dir | Out-Null }
    Copy-Item -LiteralPath $src -Destination $dst -Force
    Write-Host "copied -> $dst"
}

# 1. Horizon overlay (preserves crates/... layout)
$overlay = Join-Path $here 'horizon-overlay'
Get-ChildItem -LiteralPath $overlay -Recurse -File | ForEach-Object {
    $rel = $_.FullName.Substring($overlay.Length).TrimStart('\')
    Copy-Tracked $_.FullName (Join-Path $Hz $rel)
}

# 2. Bridge sources (Sounds progress bar + AppleSkin progress bar)
Copy-Tracked (Join-Path $here 'relink-bridge\src\lib.rs') (Join-Path $Bridge 'src\lib.rs')
Copy-Tracked (Join-Path $here 'relink-bridge\src\appleskin_bridge.rs') (Join-Path $Bridge 'src\appleskin_bridge.rs')

# 3. relink-h main.rs (fresh marker after apply/build --apply-out)
if (-not $SkipRelinkH) {
    if (Test-Path -LiteralPath $RelinkHMain) {
        Copy-Item -LiteralPath $RelinkHMain -Destination ($RelinkHMain + '.bak-boot-screen') -Force
    }
    Copy-Tracked (Join-Path $here 'relink-h\main.rs') $RelinkHMain
}

Write-Host ''
Write-Host 'Sync done. Next:'
Write-Host '  1) rebuild relink-h:  cd D:\relink-h-new\relink-h ; cargo build --release'
Write-Host '  2) rebuild Horizon baseline: powershell -ExecutionPolicy Bypass -File D:\relink-h-work\build_bridge_appleskin.ps1'
Write-Host '  3) rebuild patch with --apply-out (writes <exe>.relink-fresh) and start via start-moded.bat once'