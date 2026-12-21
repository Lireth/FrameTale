# FrameTale Video Editor — 安装脚本（按用户安装，无需管理员权限）
#
# 用法：
#   powershell -ExecutionPolicy Bypass -File install.ps1 [-NoLaunch] [-Quiet]
#
# 安装内容：
#   %LOCALAPPDATA%\Programs\FrameTale\   程序文件（含卸载脚本）
#   开始菜单 + 桌面快捷方式
#   HKCU 卸载信息（设置 → 应用 中可卸载）
#   .frametale 项目文件关联

[CmdletBinding()]
param(
    [switch]$NoLaunch,
    [switch]$Quiet
)

$ErrorActionPreference = 'Stop'

$AppName        = 'FrameTale Video Editor'
$AppExe         = 'FrameTale.exe'
$AppVersion     = '0.1.0-beta'
$Publisher      = 'FrameTale'
$SourceDir      = Split-Path -Parent $MyInvocation.MyCommand.Definition
$InstallDir     = Join-Path $env:LOCALAPPDATA 'Programs\FrameTale'
$UninstallKey   = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\FrameTale'
$StartMenuDir   = Join-Path $env:APPDATA 'Microsoft\Windows\Start Menu\Programs'
$ShortcutPath   = Join-Path $StartMenuDir "$AppName.lnk"
$DesktopLink    = Join-Path ([Environment]::GetFolderPath('Desktop')) "$AppName.lnk"

function Write-Step([string]$Message) {
    if (-not $Quiet) { Write-Host "  $Message" }
}

Write-Host "FrameTale Video Editor $AppVersion 安装程序" -ForegroundColor Cyan

# 1) 检查源文件
$sourceExe = Join-Path $SourceDir $AppExe
if (-not (Test-Path $sourceExe)) {
    throw "安装包不完整：找不到 $AppExe"
}

# 2) 结束正在运行的实例（否则 exe 被占用无法替换）
$running = Get-Process -Name 'FrameTale' -ErrorAction SilentlyContinue
if ($running) {
    Write-Step '关闭正在运行的 FrameTale…'
    $running | Stop-Process -Force
    Start-Sleep -Milliseconds 400
}

# 3) 复制程序文件
Write-Step "安装到 $InstallDir"
New-Item -ItemType Directory -Force -Path $InstallDir | Out-Null
Get-ChildItem -Path $SourceDir -File | Where-Object {
    $_.Name -notin @('install.ps1', 'install.cmd')
} | ForEach-Object {
    Copy-Item -Path $_.FullName -Destination (Join-Path $InstallDir $_.Name) -Force
}

# 4) 生成卸载脚本
$uninstallSource = Join-Path $SourceDir 'uninstall.ps1'
if (Test-Path $uninstallSource) {
    Copy-Item -Path $uninstallSource -Destination (Join-Path $InstallDir 'uninstall.ps1') -Force
}

# 5) 快捷方式
Write-Step '创建快捷方式'
$shell = New-Object -ComObject WScript.Shell
$target = Join-Path $InstallDir $AppExe
foreach ($link in @($ShortcutPath, $DesktopLink)) {
    $shortcut = $shell.CreateShortcut($link)
    $shortcut.TargetPath = $target
    $shortcut.WorkingDirectory = $InstallDir
    $shortcut.IconLocation = "$target,0"
    $shortcut.Description = $AppName
    $shortcut.Save()
}

# 6) 卸载信息（设置 → 应用 里可见）
Write-Step '注册卸载信息'
New-Item -Path $UninstallKey -Force | Out-Null
$estimatedSizeKb = [int]((Get-ChildItem $InstallDir -Recurse -File | Measure-Object Length -Sum).Sum / 1KB)
Set-ItemProperty -Path $UninstallKey -Name 'DisplayName'     -Value $AppName
Set-ItemProperty -Path $UninstallKey -Name 'DisplayVersion'  -Value $AppVersion
Set-ItemProperty -Path $UninstallKey -Name 'Publisher'       -Value $Publisher
Set-ItemProperty -Path $UninstallKey -Name 'DisplayIcon'     -Value "$target,0"
Set-ItemProperty -Path $UninstallKey -Name 'InstallLocation' -Value $InstallDir
Set-ItemProperty -Path $UninstallKey -Name 'EstimatedSize'   -Value $estimatedSizeKb -Type DWord
Set-ItemProperty -Path $UninstallKey -Name 'NoModify'        -Value 1 -Type DWord
Set-ItemProperty -Path $UninstallKey -Name 'NoRepair'        -Value 1 -Type DWord
Set-ItemProperty -Path $UninstallKey -Name 'UninstallString' -Value "powershell.exe -ExecutionPolicy Bypass -File `"$(Join-Path $InstallDir 'uninstall.ps1')`""

# 7) .frametale 文件关联（按用户，不污染系统级关联）
Write-Step '关联 .frametale 项目文件'
$progId = 'FrameTale.Project'
$classesRoot = 'HKCU:\Software\Classes'
New-Item -Path "$classesRoot\$progId\shell\open\command" -Force | Out-Null
New-Item -Path "$classesRoot\$progId\DefaultIcon" -Force | Out-Null
Set-ItemProperty -Path "$classesRoot\$progId" -Name '(Default)' -Value 'FrameTale 项目'
Set-ItemProperty -Path "$classesRoot\$progId\DefaultIcon" -Name '(Default)' -Value "$target,0"
Set-ItemProperty -Path "$classesRoot\$progId\shell\open\command" -Name '(Default)' -Value "`"$target`" --open `"%1`""
New-Item -Path "$classesRoot\.frametale" -Force | Out-Null
Set-ItemProperty -Path "$classesRoot\.frametale" -Name '(Default)' -Value $progId

Write-Host ''
Write-Host "安装完成：$InstallDir" -ForegroundColor Green
Write-Host '卸载：设置 → 应用 → 已安装的应用 → FrameTale Video Editor' -ForegroundColor DarkGray

if (-not $NoLaunch) {
    Start-Process -FilePath $target -WorkingDirectory $InstallDir
}
