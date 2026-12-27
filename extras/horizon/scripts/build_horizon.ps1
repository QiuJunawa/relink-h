<#
.SYNOPSIS
  构建 Horizon 真实基线（horizon-official），自带实时进度与心跳输出；也可只监控一次正在运行的构建。

.DESCRIPTION
  默认模式：带序号 + 耗时的控制台进度运行 `cargo build --locked --profile fast -p horizon-official --bin horizon-official`，
            每 10 秒无输出时打印一次心跳（cargo/rustc 的 CPU、内存和系统空闲内存），
            结束后把 exe 复制到 relink-dist\horizon-baseline.exe，检查 .map 中 15 个 relink_mt_* 符号是否齐全。
  -Watch 模式：不启动新构建，只实时跟踪 D:\relink-h-work\build-horizon.log 里最近一轮构建并显示心跳。

.EXAMPLE
  pwsh -NoProfile -File D:\relink-h-work\build-horizon.ps1
  pwsh -NoProfile -File D:\relink-h-work\build-horizon.ps1 -Watch
  pwsh -NoProfile -File D:\relink-h-work\build-horizon.ps1 -KeepOpen
#>
[CmdletBinding()]
param(
    [switch]$Watch,
    [switch]$KeepOpen,
    [string]$Root = 'D:\relink-h-work'
)

$ErrorActionPreference = 'Continue'
try { [Console]::OutputEncoding = [System.Text.Encoding]::UTF8 } catch {}

$hz       = Join-Path $Root 'hz-latest'
$dist     = Join-Path $Root 'relink-dist'
$log      = Join-Path $Root 'build-horizon.log'
$map      = Join-Path $dist 'horizon-baseline.map'
$pdb      = Join-Path $dist 'horizon-baseline.pdb'
$exeSrc   = Join-Path $hz 'target\fast\horizon-official.exe'
$exeDst   = Join-Path $dist 'horizon-baseline.exe'

$mtNames = @(
    'relink_mt_read_menu_id', 'relink_mt_hovered_slot', 'relink_mt_slot_kinds', 'relink_mt_carried_count',
    'relink_mt_slot_count_at', 'relink_mt_same_kind', 'relink_mt_is_bundle', 'relink_mt_slot_holds',
    'relink_mt_stack_limit', 'relink_mt_quick_craft_count', 'relink_mt_quick_move_landing',
    'relink_mt_cancel_quick_craft', 'relink_mt_click', 'relink_mt_enabled', 'relink_mt_wheel_enabled'
)

function Now { Get-Date -Format 'HH:mm:ss' }

function Show-Heartbeat {
    param([int]$Unit, [TimeSpan]$Elapsed)
    $procs = Get-Process cargo, rustc, link -ErrorAction SilentlyContinue
    $parts = @()
    foreach ($p in $procs) {
        $parts += ("{0}#{1} CPU {2:N0}s {3}MB" -f $p.ProcessName, $p.Id, $p.CPU, [int]($p.WorkingSet64 / 1MB))
    }
    if ($parts.Count -eq 0) { $parts += '无 cargo/rustc/link 进程' }
    $free = -1
    try { $free = [int]((Get-CimInstance Win32_OperatingSystem -ErrorAction Stop).FreePhysicalMemory / 1024) } catch {}
    $line = "---- [{0}] 已跑 {1} | 已见 {2} 个编译单元 | {3} | 空闲内存 {4}MB" -f (Now), $Elapsed.ToString('hh\:mm\:ss'), $Unit, ($parts -join '; '), $free
    Write-Host $line -ForegroundColor DarkGray
}

function Write-LogLine {
    param([string]$Text, [string]$Color = '')
    Add-Content -LiteralPath $log -Value $Text -Encoding UTF8
    if ($Color) { Write-Host $Text -ForegroundColor $Color } else { Write-Host $Text }
}

# ---------------------------------------------------------------- -Watch 模式
if ($Watch) {
    if (-not (Test-Path -LiteralPath $log)) { Write-Host "找不到日志：$log" -ForegroundColor Red; exit 1 }
    Write-Host "监控中：$log （Ctrl+C 退出）" -ForegroundColor Cyan
    $lines = @(Get-Content -LiteralPath $log -Encoding UTF8)
    $startIdx = -1
    for ($i = $lines.Count - 1; $i -ge 0; $i--) { if ($lines[$i] -match '==== start') { $startIdx = $i; break } }
    if ($startIdx -lt 0) { $startIdx = 0 }
    $startAt = $null
    if ($lines[$startIdx] -match '==== start (\d\d):(\d\d):(\d\d)') {
        $t = (Get-Date).Date.AddHours([int]$Matches[1]).AddMinutes([int]$Matches[2]).AddSeconds([int]$Matches[3])
        if ($t -gt (Get-Date)) { $t = $t.AddDays(-1) }
        $startAt = $t
    }
    for ($i = $startIdx; $i -lt $lines.Count; $i++) {
        $c = if ($lines[$i] -match 'BUILD SCRIPT DONE') { 'Green' } elseif ($lines[$i] -match '^error|LNK\d+') { 'Red' } else { '' }
        if ($c) { Write-Host $lines[$i] -ForegroundColor $c } else { Write-Host $lines[$i] }
    }
    $seen = $lines.Count
    $unit = 0
    foreach ($l in $lines[$startIdx..($lines.Count - 1)]) { if ($l -match '^\s*\d+\s*\|\s*\d+m') { $unit++ } }
    $done = ($lines.Count -gt 0 -and $lines[-1] -match 'BUILD SCRIPT DONE')
    $lastBeat = Get-Date
    while (-not $done) {
        Start-Sleep -Milliseconds 1500
        $cur = @(Get-Content -LiteralPath $log -Encoding UTF8 -ErrorAction SilentlyContinue)
        if ($cur.Count -gt $seen) {
            for ($i = $seen; $i -lt $cur.Count; $i++) {
                $l = $cur[$i]
                if ($l -match '^\s*\d+\s*\|\s*\d+m') { $unit++; Write-Host $l -ForegroundColor White }
                elseif ($l -match 'BUILD SCRIPT DONE') { Write-Host $l -ForegroundColor Green; $done = $true }
                elseif ($l -match '^error|LNK\d+|fatal error') { Write-Host $l -ForegroundColor Red }
                else { Write-Host $l }
            }
            $seen = $cur.Count
            $lastBeat = Get-Date
        } elseif (((Get-Date) - $lastBeat).TotalSeconds -ge 10) {
            $elapsed = if ($startAt) { (Get-Date) - $startAt } else { [TimeSpan]::Zero }
            Show-Heartbeat -Unit $unit -Elapsed $elapsed
            $lastBeat = Get-Date
        }
    }
    Write-Host "构建脚本已结束。" -ForegroundColor Cyan
    exit 0
}

# ---------------------------------------------------------------- 构建模式
if (-not (Test-Path -LiteralPath $hz)) { Write-Host "找不到 Horizon 源码目录：$hz" -ForegroundColor Red; exit 1 }
New-Item -ItemType Directory -Force -Path $dist | Out-Null

$env:CARGO_HOME = 'D:\rust\cargo'
$env:RUSTUP_HOME = 'D:\rust\rustup'
if (-not ($env:Path -split ';' | Where-Object { $_.TrimEnd('\') -ieq 'D:\rust\cargo\bin' })) {
    $env:Path = "D:\rust\cargo\bin;$env:Path"
}
$env:CARGO_BUILD_JOBS = '3'
$env:CARGO_INCREMENTAL = '0'
$env:RUSTC_BOOTSTRAP = '1'
$env:CARGO_TERM_COLOR = 'never'
# 注意：/INCLUDE:relink_mt_* 不能放进全局 RUSTFLAGS，否则会作用于所有 crate 的 build script 链接（LNK2001）。
# relink_mt_* 由 relink-mouse-bridge 里的 #[used] KEEP_MT_EXPORTS 保活（与 relink-bridge 的 KEEP_HOST_EXPORTS 相同做法）。
$env:RUSTFLAGS = "-Zthreads=8 -C link-arg=/MAP:$map -C link-arg=/MAPINFO:EXPORTS -C link-arg=/DEBUG -C link-arg=/PDB:$pdb"

$cargo = (Get-Command cargo -ErrorAction SilentlyContinue)
if (-not $cargo) { Write-Host '找不到 cargo.exe（D:\rust\cargo\bin）' -ForegroundColor Red; exit 1 }

$scriptStart = Get-Date
Add-Content -LiteralPath $log -Value "==== start $(Get-Date -Format HH:mm:ss) ====" -Encoding UTF8
Write-Host "Horizon 基线构建开始 $(Get-Date -Format 'yyyy-MM-dd HH:mm:ss')" -ForegroundColor Cyan
Write-Host "  cargo   : $($cargo.Source)"
Write-Host "  源码    : $hz"
Write-Host "  产物    : $exeSrc"
Write-Host "  日志    : $log"
Write-Host "  RUSTFLAGS=$env:RUSTFLAGS"
Write-Host ''

$psi = [System.Diagnostics.ProcessStartInfo]::new()
$psi.FileName = $cargo.Source
$psi.Arguments = 'build --locked --profile fast -p horizon-official --bin horizon-official'
$psi.WorkingDirectory = $hz
$psi.UseShellExecute = $false
$psi.RedirectStandardError = $true
$psi.RedirectStandardOutput = $true
$psi.CreateNoWindow = $true
$proc = [System.Diagnostics.Process]::new()
$proc.StartInfo = $psi
[void]$proc.Start()
$stdoutTask = $proc.StandardOutput.ReadToEndAsync()
$errTask = $proc.StandardError.ReadLineAsync()

$sw = [System.Diagnostics.Stopwatch]::StartNew()
$unit = 0
$lastBeat = Get-Date
$tail = [System.Collections.Generic.Queue[string]]::new()
$runLog = [System.Collections.Generic.List[string]]::new()  # 本轮全部行（不带时间戳），结束时追加写入日志文件

while ($true) {
    if ($errTask.Wait(1000)) {
        $line = $errTask.Result
        if ($null -eq $line) { break }
        if ($line -match '^\s+Compiling\s+(\S+)\s') {
            $unit++
            $secs = [int]$sw.Elapsed.TotalSeconds
            $out = "{0,4} | {1,3}m{2:00}s | {3}" -f $unit, [math]::Floor($secs / 60), ($secs % 60), $Matches[1]
            Write-Host $out
            $runLog.Add($out)
        } else {
            Write-Host $line
            $runLog.Add($line)
            $tail.Enqueue($line)
            if ($tail.Count -gt 40) { [void]$tail.Dequeue() }
        }
        $lastBeat = Get-Date
        $errTask = $proc.StandardError.ReadLineAsync()
    } elseif (((Get-Date) - $lastBeat).TotalSeconds -ge 10) {
        Show-Heartbeat -Unit $unit -Elapsed $sw.Elapsed
        $lastBeat = Get-Date
    }
}
$proc.WaitForExit()
$code = $proc.ExitCode
$sw.Stop()

# 把本轮 cargo 输出落到日志
if ($runLog.Count -gt 0) { Add-Content -LiteralPath $log -Value $runLog -Encoding UTF8 }
$stdoutText = ''
try { $stdoutText = $stdoutTask.GetAwaiter().GetResult() } catch {}
if ($stdoutText) { Add-Content -LiteralPath $log -Value $stdoutText -Encoding UTF8 }

Write-Host ''
Write-LogLine ("cargo exit {0} after {1} min, {2} units in this run" -f $code, [int]$sw.Elapsed.TotalMinutes, $unit)

$ok = $false
if ($code -eq 0 -and (Test-Path -LiteralPath $exeSrc) -and ((Get-Item -LiteralPath $exeSrc).LastWriteTime -ge $scriptStart)) {
    Copy-Item -LiteralPath $exeSrc -Destination $exeDst -Force
    $ok = $true
    $fi = Get-Item -LiteralPath $exeDst
    Write-LogLine ("copied exe {0} ({1})" -f $fi.Length, $fi.LastWriteTime.ToString('HH:mm:ss')) 'Green'
} elseif (Test-Path -LiteralPath $exeSrc) {
    $fi = Get-Item -LiteralPath $exeSrc
    Write-LogLine ("exe 未刷新（仍是旧文件 {0}），未复制" -f $fi.LastWriteTime.ToString('HH:mm:ss')) 'Yellow'
}

$found = @()
$missing = @()
if (Test-Path -LiteralPath $map) {
    $mapText = Get-Content -LiteralPath $map -Raw -Encoding UTF8 -ErrorAction SilentlyContinue
    if ($mapText) {
        foreach ($n in $mtNames) {
            if ($mapText -match [regex]::Escape($n)) { $found += $n } else { $missing += $n }
        }
    }
}

$doneLine = "BUILD SCRIPT DONE exit=$code map=$(Test-Path -LiteralPath $map) pdb=$(Test-Path -LiteralPath $pdb) relink_mt=$($found.Count)/15"
Write-LogLine $doneLine $(if ($ok) { 'Green' } else { 'Red' })

Write-Host ''
Write-Host '================ 构建结果 ================' -ForegroundColor Cyan
$baseStatus = if ($ok) { '已更新到 relink-dist' } else { '未更新' }
Write-Host ("  退出码 {0} | 耗时 {1:mm\:ss} | 本轮编译单元 {2} | 基线{3}" -f $code, $sw.Elapsed, $unit, $baseStatus)
Write-Host ("  .map 中 relink_mt_* 符号: {0}/15" -f $found.Count)
if ($missing.Count -gt 0) {
    Write-Host ("  缺少: {0}" -f ($missing -join ', ')) -ForegroundColor Yellow
    Write-Host '  （若 /OPT:REF 回收了符号，下一步在 horizon-official\build.rs 加 cargo:rustc-link-arg-bin=/INCLUDE:... 只作用于最终 bin）' -ForegroundColor Yellow
}
if (-not $ok) {
    Write-Host '---- 最后 20 行 cargo 输出 ----' -ForegroundColor DarkYellow
    $tail | Select-Object -Last 20 | ForEach-Object { Write-Host $_ }
}
Write-Host '==========================================' -ForegroundColor Cyan

if ($KeepOpen) { [void](Read-Host '按回车关闭窗口') }
if ($ok) { exit 0 } else { exit 1 }