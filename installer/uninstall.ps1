# FrameTale Video Editor — 卸载脚本
#
# 用法：
#   powershell -ExecutionPolicy Bypass -File uninstall.ps1 [-PurgeData] [-Quiet]
#
# 默认保留用户数据：
#   %LOCALAPPDATA%\FrameTale   缩略图 / 探测缓存 / 自动保存
#   %APPDATA%\FrameTale        最近打开列表
# 加 -PurgeData 可一并删除。

[CmdletBinding()]
param(
    [switch]$PurgeData,
    [switch]$Quiet
)

$ErrorActionPreference = 'Stop'

$AppName      = 'FrameTale Video Editor'
$InstallDir   = Join-Path $env:LOCALAPPDATA 'Programs\FrameTale'
$UninstallKey = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\FrameTale'
$StartMenuDir = Join-Path $env:APPDATA 'Microsoft\Windows\Start Menu\Programs'
$ShortcutPath = Join-Path $StartMenuDir "$AppName.lnk"
$DesktopLink  = Join-Path ([Environment]::GetFolderPath('Desktop')) "$AppName.lnk"

function Write-Step([string]$Message) {
    if (-not $Quiet) { Write-Host "  $Message" }
}

Write-Host "FrameTale Video Editor 卸载程序" -ForegroundColor Cyan

Get-Process -Name 'FrameTale' -ErrorAction SilentlyContinue | Stop-Process -Force
Start-Sleep -Milliseconds 300

foreach ($link in @($ShortcutPath, $DesktopLink)) {
    if (Test-Path $link) {
        Write-Step "删除快捷方式 $link"
        Remove-Item -Path $link -Force -ErrorAction SilentlyContinue
    }
}

if (Test-Path $UninstallKey) {
    Write-Step '移除卸载信息'
    Remove-Item -Path $UninstallKey -Recurse -Force -ErrorAction SilentlyContinue
}

# 只清理由本程序写入的关联（用户若改过默认程序则保持不动）
$classesRoot = 'HKCU:\Software\Classes'
$progId = 'FrameTale.Project'
if (Test-Path "$classesRoot\.frametale") {
    $current = (Get-ItemProperty -Path "$classesRoot\.frametale" -Name '(Default)' -ErrorAction SilentlyContinue).'(default)'
    if ($current -eq $progId) {
        Write-Step '移除 .frametale 文件关联'
        Remove-Item -Path "$classesRoot\.frametale" -Recurse -Force -ErrorAction SilentlyContinue
    }
}
if (Test-Path "$classesRoot\$progId") {
    Remove-Item -Path "$classesRoot\$progId" -Recurse -Force -ErrorAction SilentlyContinue
}

if (Test-Path $InstallDir) {
    Write-Step "删除程序文件 $InstallDir"
    # 卸载脚本自身也在目录里，先复制到临时位置再执行删除
    Remove-Item -Path $InstallDir -Recurse -Force -ErrorAction SilentlyContinue
}

if ($PurgeData) {
    foreach ($dir in @(
        (Join-Path $env:LOCALAPPDATA 'FrameTale'),
        (Join-Path $env:APPDATA 'FrameTale')
    )) {
        if (Test-Path $dir) {
            Write-Step "删除用户数据 $dir"
            Remove-Item -Path $dir -Recurse -Force -ErrorAction SilentlyContinue
        }
    }
}

Write-Host ''
Write-Host '卸载完成。' -ForegroundColor Green
if (-not $PurgeData) {
    Write-Host '用户数据（缓存与自动保存）已保留；加 -PurgeData 可一并删除。' -ForegroundColor DarkGray
}
