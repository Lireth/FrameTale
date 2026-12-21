# FrameTale Video Editor — Windows 发布打包脚本
#
# 用法（在仓库根目录）：
#   powershell -ExecutionPolicy Bypass -File installer\build-package.ps1
#
# 产物：
#   target\package\FrameTale-0.1.0-beta-win64\       免安装目录（可直接运行）
#   target\package\FrameTale-0.1.0-beta-win64.zip    免安装压缩包
#   target\package\FrameTaleSetup-0.1.0-beta.exe     单文件安装程序（IExpress）

[CmdletBinding()]
param(
    [string]$Version = '0.1.0-beta',
    [switch]$SkipBuild
)

$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent (Split-Path -Parent $MyInvocation.MyCommand.Definition)
$packageRoot = Join-Path $root 'target\package'
$payload = Join-Path $packageRoot "FrameTale-$Version-win64"
$zip = Join-Path $packageRoot "FrameTale-$Version-win64.zip"
$setup = Join-Path $packageRoot "FrameTaleSetup-$Version.exe"

Write-Host "== FrameTale $Version 打包 ==" -ForegroundColor Cyan

if (-not $SkipBuild) {
    Write-Host '编译 Release…'
    Push-Location $root
    cargo build --release
    if ($LASTEXITCODE -ne 0) { Pop-Location; throw 'Release 构建失败' }
    Pop-Location
}

$exe = Join-Path $root 'target\release\FrameTale.exe'
if (-not (Test-Path $exe)) { throw "找不到 $exe" }

if (Test-Path $payload) { Remove-Item $payload -Recurse -Force }
New-Item -ItemType Directory -Force -Path $payload | Out-Null

# 1) 程序与文档
Copy-Item $exe (Join-Path $payload 'FrameTale.exe')
Copy-Item (Join-Path $root 'LICENSE') (Join-Path $payload 'LICENSE.txt')
Copy-Item (Join-Path $root 'installer\THIRD-PARTY-NOTICES.txt') $payload
Copy-Item (Join-Path $root 'installer\README.txt') $payload
Copy-Item (Join-Path $root 'installer\install.ps1') $payload
Copy-Item (Join-Path $root 'installer\install.cmd') $payload
Copy-Item (Join-Path $root 'installer\uninstall.ps1') $payload

$manual = Join-Path $root 'docs\用户使用说明.md'
if (Test-Path $manual) {
    # 安装包内使用 ASCII 文件名：IExpress 的 CAB 打包不支持非 ASCII 文件名。
    Copy-Item $manual (Join-Path $payload 'UserGuide.md')
}

# 2) 免安装压缩包
if (Test-Path $zip) { Remove-Item $zip -Force }
Compress-Archive -Path (Join-Path $payload '*') -DestinationPath $zip -CompressionLevel Optimal
Write-Host "免安装包：$zip"

# 3) 单文件安装程序：rustc 编译自解压 stub + 追加载荷
$stubSource = Join-Path $root 'installer\stub.rs'
if (Test-Path $stubSource) {
    Write-Host '编译安装程序 stub…'
    $stubExe = Join-Path $packageRoot 'FrameTaleSetup-stub.exe'
    & rustc --edition 2021 -O $stubSource -o $stubExe
    if ($LASTEXITCODE -ne 0) { throw '安装程序 stub 编译失败' }

    $entries = New-Object System.Collections.Generic.List[byte]
    foreach ($file in (Get-ChildItem $payload -File | Sort-Object Name)) {
        $nameBytes = [System.Text.Encoding]::UTF8.GetBytes($file.Name)
        $entries.AddRange([BitConverter]::GetBytes([uint16]$nameBytes.Length))
        $entries.AddRange($nameBytes)
        $entries.AddRange([BitConverter]::GetBytes([uint64]$file.Length))
        $entries.AddRange([System.IO.File]::ReadAllBytes($file.FullName))
    }

    $stubLength = (Get-Item $stubExe).Length
    $payloadLength = $entries.Count
    $entries.AddRange([System.Text.Encoding]::ASCII.GetBytes('FTALE-PAY-1'))
    $entries.AddRange([BitConverter]::GetBytes([uint64]$stubLength))
    $entries.AddRange([BitConverter]::GetBytes([uint64]$payloadLength))

    if (Test-Path $setup) { Remove-Item $setup -Force }
    Copy-Item $stubExe $setup
    $stream = [System.IO.File]::Open($setup, [System.IO.FileMode]::Append)
    $stream.Write($entries.ToArray(), 0, $entries.Count)
    $stream.Close()
    Remove-Item $stubExe -Force
    Remove-Item ([System.IO.Path]::ChangeExtension($stubExe, '.pdb')) -Force -ErrorAction SilentlyContinue
    Write-Host "安装程序：$setup"
} else {
    Write-Warning '未找到 installer\stub.rs，跳过单文件安装程序'
}

Write-Host ''
Write-Host '产物清单：' -ForegroundColor Green
Get-ChildItem $packageRoot | Where-Object { $_.Name -like "FrameTale*" } |
    Select-Object Name, @{n = 'MB'; e = { [math]::Round($_.Length / 1MB, 1) } } |
    Format-Table -AutoSize
