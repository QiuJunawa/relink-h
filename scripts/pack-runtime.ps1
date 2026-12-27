#requires -Version 5.1
<#
.SYNOPSIS
把 Graft 工作区打包成一个开箱即用的运行时目录（或 zip）。

.DESCRIPTION
从工作区收集 horizon-baseline.exe、匹配基线的组合 .hpatch、sounds-assets 资源包、
Horizon 资源目录和 graft-launcher.exe，生成 runtime.json 与启动脚本。
玩家拿到后不需要 Horizon 源码、Rust 工具链，也不会重新构建基线。

默认按 D:\relink-h-work 的已知布局工作，通常直接运行即可：
    powershell.exe -NoProfile -ExecutionPolicy Bypass -File .\scripts\pack-runtime.ps1

.EXAMPLE
    powershell.exe -NoProfile -ExecutionPolicy Bypass -File .\scripts\pack-runtime.ps1 -Workspace D:\relink-h-work

.EXAMPLE
    # 指定补丁和启动器，输出到自定义目录
    .\scripts\pack-runtime.ps1 -Patch D:\relink-h-work\relink-dist\graft-demo-sounds.hpatch -Launcher D:\relink-h-work\graft-launcher.exe -OutDir D:\GraftRuntime-26.3-r1
#>
[CmdletBinding()]
param(
    [string]$Workspace = "D:\relink-h-work",
    [string]$OutDir = "",
    [string]$RuntimeId = "26.3-r1",
    [string]$HorizonVersion = "26.3",
    [string]$Baseline = "",
    [string]$Patch = "",
    [string]$Launcher = "",
    [string]$Resources = "",
    [string[]]$DevMods = @(),
    [string]$Commit = "",
    [switch]$ExternalResources,
    [switch]$NoZip,
    [switch]$NoChecksum,
    [switch]$AllowNoPatch,
    [switch]$NoPatch,
    [switch]$NoResources,
    [switch]$NoDevMods,
    [switch]$Force
)

$ErrorActionPreference = "Stop"
$script:stagingPath = ""

function Write-Step([string]$msg) {
    Write-Host ("[pack-runtime] " + $msg) -ForegroundColor Cyan
}

function Write-Info([string]$msg) {
    Write-Host ("              " + $msg)
}

function Remove-Staging {
    if ($script:stagingPath -and (Test-Path -LiteralPath $script:stagingPath)) {
        Remove-Item -LiteralPath $script:stagingPath -Recurse -Force -ErrorAction SilentlyContinue
    }
    $script:stagingPath = ""
}

function Stop-Pack([string]$msg) {
    Remove-Staging
    Write-Host ("[pack-runtime] 错误: " + $msg) -ForegroundColor Red
    exit 1
}

function Get-NormalizedPath([string]$p) {
    if ([string]::IsNullOrWhiteSpace($p)) { return "" }
    if (-not (Test-Path -LiteralPath $p)) { return "" }
    $full = (Resolve-Path -LiteralPath $p).Path
    if ($full.Length -gt 3) { $full = $full.TrimEnd('\', '/') }
    return $full
}

function Test-LauncherSource([string]$dir) {
    if (-not $dir) { return $false }
    $manifest = Join-Path $dir "crates\graft-launcher\Cargo.toml"
    return (Test-Path -LiteralPath $manifest -PathType Leaf)
}

function Build-Launcher([string]$srcDir) {
    $cargo = Get-Command cargo -ErrorAction SilentlyContinue
    if (-not $cargo) {
        Write-Info "未安装 cargo，无法自动编译 graft-launcher.exe"
        return ""
    }
    $manifest = Join-Path $srcDir "Cargo.toml"
    Write-Step ("未找到 graft-launcher.exe，正在编译（" + $srcDir + "）...")
    & $cargo.Source build --manifest-path $manifest --release -p graft-launcher
    if ($LASTEXITCODE -ne 0) {
        Write-Info "cargo build 失败，退出码 $LASTEXITCODE"
        return ""
    }
    $exe = Join-Path $srcDir "target\release\graft-launcher.exe"
    if (Test-Path -LiteralPath $exe -PathType Leaf) {
        return (Resolve-Path -LiteralPath $exe).Path
    }
    return ""
}

function Get-PatchInfo([string]$path) {
    $text = [System.IO.File]::ReadAllText($path)
    $sha = ""
    $m = [regex]::Match($text, '"baseline"\s*:\s*\{[^}]*"sha256"\s*:\s*"([0-9a-fA-F]{64})"')
    if ($m.Success) { $sha = $m.Groups[1].Value.ToLowerInvariant() }
    $created = [int64]0
    $m2 = [regex]::Match($text, '"created_unix"\s*:\s*(\d+)')
    if ($m2.Success) { $created = [int64]$m2.Groups[1].Value }
    $modCount = [regex]::Matches($text, '"order_index"\s*:').Count
    $item = Get-Item -LiteralPath $path
    return [pscustomobject]@{
        Path        = $path
        Sha256      = $sha
        CreatedUnix = $created
        ModCount    = $modCount
        Size        = $item.Length
        Modified    = $item.LastWriteTimeUtc
    }
}

# ---------------------------------------------------------------- 工作区校验
$workspacePath = Get-NormalizedPath $Workspace
if (-not $workspacePath) {
    Stop-Pack ("工作区不存在: " + $Workspace)
}
if (-not (Test-Path -LiteralPath $workspacePath -PathType Container)) {
    Stop-Pack ("工作区不是目录: " + $workspacePath)
}

$scriptDir = Split-Path -Parent $MyInvocation.MyCommand.Path
$repoRoot = Split-Path -Parent $scriptDir
$workspaceParent = Split-Path -Parent $workspacePath

Write-Step "Graft 运行时打包"
Write-Info ("工作区: " + $workspacePath)

# ---------------------------------------------------------------- 基线
if ([string]::IsNullOrWhiteSpace($Baseline)) {
    $baselineCandidates = @(
        (Join-Path $workspacePath "relink-dist\horizon-baseline.exe"),
        (Join-Path $workspacePath "horizon-baseline.exe")
    )
    foreach ($c in $baselineCandidates) {
        if (Test-Path -LiteralPath $c -PathType Leaf) {
            $Baseline = $c
            break
        }
    }
}
$baselinePath = Get-NormalizedPath $Baseline
if (-not $baselinePath) {
    Stop-Pack ("找不到 horizon-baseline.exe。默认查找 relink-dist\horizon-baseline.exe，可用 -Baseline 指定。")
}
$baselineItem = Get-Item -LiteralPath $baselinePath
$baselineSha = (Get-FileHash -LiteralPath $baselinePath -Algorithm SHA256).Hash.ToLowerInvariant()
$baselineSize = [int64]$baselineItem.Length
Write-Info ("基线: " + $baselinePath)
Write-Info ("SHA-256: " + $baselineSha + " (" + $baselineSize + " 字节)")

# ---------------------------------------------------------------- 启动器
$launcherPath = ""
if (-not [string]::IsNullOrWhiteSpace($Launcher)) {
    $launcherPath = Get-NormalizedPath $Launcher
    if (-not $launcherPath -or -not (Test-Path -LiteralPath $launcherPath -PathType Leaf)) {
        Stop-Pack ("找不到 graft-launcher.exe: " + $Launcher)
    }
} else {
    $exeCandidates = @(
        (Join-Path $repoRoot "target\release\graft-launcher.exe"),
        (Join-Path $workspacePath "graft-launcher.exe"),
        (Join-Path $workspacePath "relink-dist\graft-launcher.exe"),
        (Join-Path $workspacePath "graft-gh\target\release\graft-launcher.exe"),
        (Join-Path $workspacePath "relink-h\target\release\graft-launcher.exe")
    )
    if ($workspaceParent) {
        $exeCandidates += (Join-Path $workspaceParent "relink-h\target\release\graft-launcher.exe")
        $exeCandidates += (Join-Path $workspaceParent "relink-h-graft\target\release\graft-launcher.exe")
    }
    foreach ($c in $exeCandidates) {
        if ($c -and (Test-Path -LiteralPath $c -PathType Leaf)) {
            $launcherPath = (Resolve-Path -LiteralPath $c).Path
            break
        }
    }
    if (-not $launcherPath) {
        $srcCandidates = @(
            $repoRoot,
            (Join-Path $workspacePath "graft-gh"),
            (Join-Path $workspacePath "relink-h")
        )
        if ($workspaceParent) {
            $srcCandidates += (Join-Path $workspaceParent "relink-h")
            $srcCandidates += (Join-Path $workspaceParent "relink-h-graft")
        }
        foreach ($src in $srcCandidates) {
            if (Test-LauncherSource $src) {
                $built = Build-Launcher $src
                if ($built) {
                    $launcherPath = $built
                    break
                }
            }
        }
    }
}
if (-not $launcherPath) {
    Stop-Pack "找不到 graft-launcher.exe。请先更新仓库并运行 cargo build --release -p graft-launcher，或把已编译的 graft-launcher.exe 放到工作区根目录/用 -Launcher 指定。"
}
Write-Info ("启动器: " + $launcherPath)

# ---------------------------------------------------------------- 资源目录
$resourcesPath = ""
if ($NoResources) {
    Write-Info "已指定 -NoResources：不打包也不引用 Horizon 资源（由玩家本机 horizon-prepare --prepare 生成）。"
} else {
    if ([string]::IsNullOrWhiteSpace($Resources)) {
        $resCandidates = @(
            (Join-Path $workspacePath ("hz-latest\.local\horizon-client\" + $HorizonVersion)),
            (Join-Path $workspacePath "hz-latest\.local\horizon-client\26.3")
        )
        foreach ($c in $resCandidates) {
            if (Test-Path -LiteralPath $c -PathType Container) {
                $Resources = $c
                break
            }
        }
    }
    $resourcesPath = Get-NormalizedPath $Resources
    if (-not $resourcesPath -or -not (Test-Path -LiteralPath $resourcesPath -PathType Container)) {
        Stop-Pack ("找不到 Horizon 资源目录（应包含 horizon-resources.json）。默认查找 hz-latest\.local\horizon-client\26.3，可用 -Resources 指定；不带资源打包请加 -NoResources。")
    }
    if (-not (Test-Path -LiteralPath (Join-Path $resourcesPath "horizon-resources.json") -PathType Leaf)) {
        Stop-Pack ("资源目录缺少 horizon-resources.json: " + $resourcesPath)
    }
    Write-Info ("资源目录: " + $resourcesPath)
}

# ---------------------------------------------------------------- 补丁选择
$patchPath = ""
$patchInfo = $null
if ($NoPatch) {
    Write-Info "已指定 -NoPatch：忽略任何 .hpatch，生成 0 模组纯运行时（玩家可自行把补丁放进 mods\）。"
} elseif (-not [string]::IsNullOrWhiteSpace($Patch)) {
    $patchPath = Get-NormalizedPath $Patch
    if (-not $patchPath -or -not (Test-Path -LiteralPath $patchPath -PathType Leaf)) {
        Stop-Pack ("找不到补丁文件: " + $Patch)
    }
    $patchInfo = Get-PatchInfo $patchPath
    if ($patchInfo.Sha256 -ne $baselineSha) {
        Stop-Pack ("补丁不是给这份基线构建的: 补丁要求 " + $patchInfo.Sha256 + "，当前基线 " + $baselineSha)
    }
    Write-Info ("使用指定补丁: " + $patchPath)
} else {
    $relinkDist = Join-Path $workspacePath "relink-dist"
    $searchDirs = @($relinkDist, $workspacePath)
    $candidates = @()
    $seen = @{}
    foreach ($dir in $searchDirs) {
        if (Test-Path -LiteralPath $dir -PathType Container) {
            $files = Get-ChildItem -LiteralPath $dir -Filter *.hpatch -File -ErrorAction SilentlyContinue
            foreach ($f in $files) {
                if (-not $seen.ContainsKey($f.FullName)) {
                    $seen[$f.FullName] = $true
                    $info = Get-PatchInfo $f.FullName
                    if ($info.Sha256 -eq $baselineSha) {
                        $candidates += $info
                    }
                }
            }
        }
    }
    if ($candidates.Count -eq 0) {
        if ($AllowNoPatch) {
            Write-Host "[pack-runtime] 警告: 未找到匹配补丁；将生成不内置模组的通用运行时。玩家可把一个组合 .hpatch 放入 mods\。" -ForegroundColor Yellow
        } else {
            Stop-Pack ("relink-dist 下没有与当前基线匹配的 .hpatch。请先运行 relink-h build 生成补丁，用 -Patch 指定，或加 -AllowNoPatch 打包通用空运行时。")
        }
    }
    if ($candidates.Count -gt 0) {
    $sorted = @($candidates | Sort-Object -Property @{Expression="ModCount";Descending=$true}, @{Expression="CreatedUnix";Descending=$true}, @{Expression="Modified";Descending=$true})
    $chosen = $sorted[0]
    $patchPath = $chosen.Path
    $patchInfo = $chosen
    Write-Info ("自动选择组合补丁: " + (Split-Path -Leaf $patchPath) + " (" + $chosen.ModCount + " 个模组, " + $chosen.Size + " 字节)")
    if ($sorted.Count -gt 1) {
        Write-Info ("其余匹配补丁（已忽略）:")
        foreach ($other in $sorted[1..($sorted.Count - 1)]) {
            Write-Info ("  - " + (Split-Path -Leaf $other.Path) + " (" + $other.ModCount + " 个模组)")
        }
    }
    }
}

# ---------------------------------------------------------------- 资源包 dev-mod
$devSources = @()
function Add-DevSourceFromPath([string]$rawPath, [string]$fallbackName) {
    $p = Get-NormalizedPath $rawPath
    if (-not $p) { Stop-Pack ("找不到资源包: " + $rawPath) }
    if (Test-Path -LiteralPath $p -PathType Container) {
        if (-not (Test-Path -LiteralPath (Join-Path $p "horizon-mod.toml") -PathType Leaf)) {
            Stop-Pack ("资源包目录缺少 horizon-mod.toml: " + $p)
        }
        $name = Split-Path -Leaf $p
        if ($fallbackName) { $name = $fallbackName }
        $script:devSources += [pscustomobject]@{ Name = $name; Source = $p; IsZip = $false }
    } elseif ($p -match '\.zip$') {
        $name = [System.IO.Path]::GetFileNameWithoutExtension($p)
        if ($fallbackName) { $name = $fallbackName }
        $script:devSources += [pscustomobject]@{ Name = $name; Source = $p; IsZip = $true }
    } else {
        Stop-Pack ("资源包必须是含 horizon-mod.toml 的目录或 .zip: " + $p)
    }
}

if ($NoDevMods) {
    $script:devSources = @()
    Write-Info "已指定 -NoDevMods：不打包任何资源包（--dev-mod）。"
} elseif ($DevMods.Count -gt 0) {
    foreach ($item in $DevMods) {
        Add-DevSourceFromPath $item ""
    }
} else {
    $relinkDist = Join-Path $workspacePath "relink-dist"
    $foundNames = @{}
    if (Test-Path -LiteralPath $relinkDist -PathType Container) {
        $assetDirs = Get-ChildItem -LiteralPath $relinkDist -Directory -ErrorAction SilentlyContinue | Sort-Object Name
        foreach ($d in $assetDirs) {
            if (Test-Path -LiteralPath (Join-Path $d.FullName "horizon-mod.toml") -PathType Leaf) {
                $script:devSources += [pscustomobject]@{ Name = $d.Name; Source = $d.FullName; IsZip = $false }
                $foundNames[$d.Name] = $true
            }
        }
    }
    $zipCandidates = @(
        (Join-Path $relinkDist "sounds-assets.zip"),
        (Join-Path $workspacePath "sounds-assets.zip")
    )
    foreach ($z in $zipCandidates) {
        if (Test-Path -LiteralPath $z -PathType Leaf) {
            $name = [System.IO.Path]::GetFileNameWithoutExtension($z)
            if (-not $foundNames.ContainsKey($name)) {
                $script:devSources += [pscustomobject]@{ Name = $name; Source = (Resolve-Path -LiteralPath $z).Path; IsZip = $true }
                $foundNames[$name] = $true
                break
            }
        }
    }
}
if (-not $NoDevMods -and $script:devSources.Count -eq 0) {
    Write-Host "[pack-runtime] 警告: 没找到资源包（horizon-mod.toml / sounds-assets.zip）；运行时将不挂载 --dev-mod。" -ForegroundColor Yellow
} elseif ($script:devSources.Count -gt 0) {
    Write-Info ("资源包: " + (($script:devSources | ForEach-Object { $_.Name }) -join ", "))
}

# ---------------------------------------------------------------- 输出目录
if ([string]::IsNullOrWhiteSpace($OutDir)) {
    $OutDir = Join-Path $workspacePath ("dist\GraftRuntime-" + $RuntimeId)
}
$outFull = [System.IO.Path]::GetFullPath($OutDir)
if ($outFull.Length -gt 3) { $outFull = $outFull.TrimEnd('\', '/') }
$outParent = Split-Path -Parent $outFull
if (-not $outParent) { Stop-Pack ("无效输出目录: " + $OutDir) }
if (-not (Test-Path -LiteralPath $outParent -PathType Container)) {
    New-Item -ItemType Directory -Path $outParent -Force | Out-Null
}
if (Test-Path -LiteralPath $outFull) {
    if (-not (Test-Path -LiteralPath $outFull -PathType Container)) {
        Stop-Pack ("输出路径已存在但不是目录: " + $outFull)
    }
    $hasRuntimeJson = Test-Path -LiteralPath (Join-Path $outFull "runtime.json") -PathType Leaf
    $children = @(Get-ChildItem -LiteralPath $outFull -Force -ErrorAction SilentlyContinue)
    if (-not $hasRuntimeJson -and $children.Count -gt 0 -and -not $Force) {
        Stop-Pack ("输出目录已存在且不像 Graft 运行时: " + $outFull + "（使用 -Force 覆盖，或用 -OutDir 换目录）")
    }
}

$stamp = [Guid]::NewGuid().ToString("N").Substring(0, 8)
$staging = Join-Path $outParent (".graft-runtime-pack-" + $stamp)
$script:stagingPath = $staging
New-Item -ItemType Directory -Path (Join-Path $staging "mods") -Force | Out-Null
$utf8NoBom = New-Object System.Text.UTF8Encoding($false)
$utf8Bom = New-Object System.Text.UTF8Encoding($true)

try {
    # ------------------------------------------------------------ 复制启动器/基线/补丁
    Write-Step "复制启动器与基线..."
    Copy-Item -LiteralPath $launcherPath -Destination (Join-Path $staging "graft-launcher.exe") -Force
    Copy-Item -LiteralPath $baselinePath -Destination (Join-Path $staging "horizon-baseline.exe") -Force
    if ($patchPath) {
        Copy-Item -LiteralPath $patchPath -Destination (Join-Path $staging "mods\bundle.hpatch") -Force
    } else {
        $modsReadme = @"
把组合补丁放在这个目录：

  mods\bundle.hpatch

新版启动器可合并多个由当前 relink-h 生成的 .hpatch；旧版最终补丁或抢占同一
Hook 槽位的模组仍需在构建时用多个 --mod 合成一个 bundle.hpatch。

带 horizon-mod.toml 的资源包目录也可以放在 mods\ 下，启动器会自动作为 dev-mod 挂载。
"@
        [System.IO.File]::WriteAllText((Join-Path $staging "mods\README.txt"), $modsReadme.Replace("`n", "`r`n"), $utf8Bom)
    }

    # ------------------------------------------------------------ 复制资源包
    $devNames = @()
    if ($script:devSources.Count -gt 0) {
        Write-Step "复制模组资源包..."
        $idx = 0
        foreach ($d in $script:devSources) {
            $dest = Join-Path $staging $d.Name
            if ($d.IsZip) {
                $tmp = Join-Path $staging (".devmod-tmp-" + $idx)
                if (Test-Path -LiteralPath $tmp) { Remove-Item -LiteralPath $tmp -Recurse -Force }
                Write-Info ("解压 " + (Split-Path -Leaf $d.Source))
                Expand-Archive -LiteralPath $d.Source -DestinationPath $tmp -Force
                $toml = Get-ChildItem -LiteralPath $tmp -Recurse -Filter horizon-mod.toml -File -ErrorAction SilentlyContinue | Select-Object -First 1
                if (-not $toml) {
                    Stop-Pack ("zip 中找不到 horizon-mod.toml: " + $d.Source)
                }
                $srcRoot = Split-Path -Parent $toml.FullName
                New-Item -ItemType Directory -Path $dest -Force | Out-Null
                Get-ChildItem -LiteralPath $srcRoot -Force | ForEach-Object {
                    Copy-Item -LiteralPath $_.FullName -Destination $dest -Recurse -Force
                }
                Remove-Item -LiteralPath $tmp -Recurse -Force -ErrorAction SilentlyContinue
            } else {
                Write-Info ("复制 " + $d.Name)
                Copy-Item -LiteralPath $d.Source -Destination $dest -Recurse -Force
            }
            $devNames += $d.Name
            $idx += 1
        }
    }

    # ------------------------------------------------------------ 复制 Horizon 资源
    if ($NoResources) {
        $resourcesField = $null
        Write-Step "不包含 Horizon 资源（玩家本机 horizon-prepare --prepare 提供）"
    } elseif ($ExternalResources) {
        $resourcesField = $resourcesPath
        Write-Step "资源目录保持外部引用（不复制）"
    } else {
        Write-Step "复制 Horizon 资源（可能较大，请稍候）..."
        Copy-Item -LiteralPath $resourcesPath -Destination (Join-Path $staging "resources") -Recurse -Force
        $resourcesField = "resources"
    }

    # ------------------------------------------------------------ Horizon commit
    if ([string]::IsNullOrWhiteSpace($Commit)) {
        $hzRoot = Join-Path $workspacePath "hz-latest"
        if (Test-Path -LiteralPath (Join-Path $hzRoot ".git")) {
            try {
                $gitOut = & git -C $hzRoot rev-parse HEAD 2>$null
                if ($LASTEXITCODE -eq 0 -and $gitOut) {
                    $Commit = ($gitOut | Select-Object -First 1).ToString().Trim()
                }
            } catch {
                $Commit = ""
            }
        }
    }

    # ------------------------------------------------------------ runtime.json
    Write-Step "生成 runtime.json..."
    $manifest = [ordered]@{
        format = 1
        id = $RuntimeId
        horizon = $HorizonVersion
    }
    if (-not [string]::IsNullOrWhiteSpace($Commit)) {
        $manifest["commit"] = $Commit
    }
    $manifest["baseline_file"] = "horizon-baseline.exe"
    $manifest["baseline_sha256"] = $baselineSha
    $manifest["baseline_size"] = $baselineSize
    if ($null -ne $resourcesField) {
        $manifest["resources"] = $resourcesField
    }
    $manifest["dev_mods"] = [string[]]$devNames
    $manifest["bundled_patch"] = if ($patchPath) { "mods/bundle.hpatch" } else { $null }
    $json = $manifest | ConvertTo-Json -Depth 6
    [System.IO.File]::WriteAllText((Join-Path $staging "runtime.json"), $json + "`n", $utf8NoBom)

    # ------------------------------------------------------------ 启动脚本 / 说明
    $startCmd = @"
@echo off
setlocal
cd /d "%~dp0"
"%~dp0graft-launcher.exe" run %*
set "CODE=%ERRORLEVEL%"
echo.
if not "%CODE%"=="0" (
  echo [Graft] Horizon exited with code %CODE%.
  pause
) else (
  echo [Graft] Horizon exited normally.
)
exit /b %CODE%
"@
    [System.IO.File]::WriteAllText((Join-Path $staging "start-graft.cmd"), $startCmd.Replace("`n", "`r`n"), $utf8NoBom)

    if ($patchPath) {
        $firstStartText = @"
首次启动
  启动器会把 mods\bundle.hpatch 合并进基线并写入 cache\，只做一次（约 30-60 秒）；
  之后只要补丁和基线不变，启动器直接复用 cache 里的 moded exe，秒开。
  合并后的第一次启动会显示一次合并加载界面；后续启动不再显示。
"@
        $modsLine = "  mods\bundle.hpatch     组合模组补丁"
    } else {
        $firstStartText = @"
模组安装
  本包是通用运行时，未内置模组补丁。把与基线匹配的一个或多个 .hpatch 放入 mods\，
  然后启动即可。增删或更换补丁后，启动器会自动重新合并。
  旧版补丁、缺少可重链接元数据的补丁，或抢占同一 Hook 槽位的模组，需要预先合成 bundle。
"@
        $modsLine = "  mods\                  组合补丁与资源包目录"
    }

    if ($NoResources) {
        $resourcesHeaderNote = "本包不附带 Horizon 游戏资源：玩家本机需先准备好 Horizon 资源（运行 Horizon 的 horizon-prepare --prepare，或按游戏提示准备）。"
        $resourceDirLine = "  （无 resources\：本包不附带游戏资源，由玩家本机 prepare 生成）"
    } elseif ($ExternalResources) {
        $resourcesHeaderNote = ""
        $resourceDirLine = "  （无 resources\：运行时清单引用外部资源路径）"
    } else {
        $resourcesHeaderNote = ""
        $resourceDirLine = "  resources\             Horizon 游戏资源"
    }

    $readmeText = @"
Graft 运行时包 $RuntimeId（Horizon $HorizonVersion）
============================================================

这个目录已经是可直接运行的运行时，不需要 Horizon 源码、Rust 工具链，也不会重建基线。
$resourcesHeaderNote

启动方式
  1) 双击 start-graft.cmd
  2) 或在命令行运行：
       graft-launcher.exe run

$firstStartText

目录说明
  graft-launcher.exe     命令行启动器
  runtime.json           运行时清单（基线校验、资源路径）
  horizon-baseline.exe   预构建 Graft/Horizon 基线（不要手改）
$modsLine
$resourceDirLine
  <资源包>\             模组资源包（音效/翻译/贴图等）
  cache\                 首次运行后自动生成，可随时删除重建
"@
    [System.IO.File]::WriteAllText((Join-Path $staging "README.txt"), $readmeText, $utf8Bom)

    # ------------------------------------------------------------ 替换输出目录
    if (Test-Path -LiteralPath $outFull) {
        try {
            Remove-Item -LiteralPath $outFull -Recurse -Force
        } catch {
            Stop-Pack ("无法删除旧输出目录（可能被占用）: " + $outFull + " -> " + $_.Exception.Message)
        }
    }
    Move-Item -LiteralPath $staging -Destination $outFull
    $script:stagingPath = ""

    # ------------------------------------------------------------ 压缩 zip
    $zipPath = ""
    $checksumPath = ""
    if (-not $NoZip) {
        Write-Step "压缩运行时 zip（基线约 200MB，可能需要一点时间）..."
        Add-Type -AssemblyName System.IO.Compression.FileSystem
        $zipPath = $outFull + ".zip"
        if (Test-Path -LiteralPath $zipPath) { Remove-Item -LiteralPath $zipPath -Force }
        [System.IO.Compression.ZipFile]::CreateFromDirectory($outFull, $zipPath, [System.IO.Compression.CompressionLevel]::Optimal, $true)
        if (-not $NoChecksum) {
            $zipHash = (Get-FileHash -LiteralPath $zipPath -Algorithm SHA256).Hash.ToLowerInvariant()
            $checksumPath = $zipPath + ".sha256"
            $checksumLine = $zipHash + "  " + (Split-Path -Leaf $zipPath) + "`n"
            [System.IO.File]::WriteAllText($checksumPath, $checksumLine, $utf8NoBom)
        }
    }

    # ------------------------------------------------------------ 汇总
    Write-Host ""
    Write-Host "[pack-runtime] 打包完成" -ForegroundColor Green
    Write-Info ("运行时目录 : " + $outFull)
    if ($zipPath) {
        $zipSize = [math]::Round((Get-Item -LiteralPath $zipPath).Length / 1MB, 2)
        Write-Info ("压缩包     : " + $zipPath + " (" + $zipSize + " MB)")
        if ($checksumPath) {
            Write-Info ("SHA256     : " + $checksumPath)
        }
        Write-Host ""
        Write-Host "上传 GitHub Release（确认 tag 后执行）：" -ForegroundColor Cyan
        Write-Host ("  gh release create runtime-" + $RuntimeId + " `"$zipPath`"") -ForegroundColor Gray
        if ($checksumPath) { Write-Host ("    `"$checksumPath`"") -ForegroundColor Gray }
        Write-Host "    --repo QiuJunawa/relink-h --title `"Graft Runtime $RuntimeId`" --generate-notes" -ForegroundColor Gray
    }
    Write-Info ("启动器     : " + (Join-Path $outFull "graft-launcher.exe") + " run")
    Write-Info ("或双击     : " + (Join-Path $outFull "start-graft.cmd"))
    Write-Info ("运行时 ID  : " + $RuntimeId)
    Write-Info ("基线 SHA   : " + $baselineSha)
    if ($devNames.Count -gt 0) {
        Write-Info ("资源包     : " + ($devNames -join ", "))
    }
    exit 0
} catch {
    Stop-Pack ("打包失败: " + $_.Exception.Message)
}
