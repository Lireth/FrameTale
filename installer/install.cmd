@echo off
rem FrameTale Video Editor 安装入口（双击启动）
setlocal
set SCRIPT=%~dp0install.ps1
powershell.exe -NoProfile -ExecutionPolicy Bypass -File "%SCRIPT%" %*
if errorlevel 1 (
    echo.
    echo 安装失败，请检查上面输出的错误信息。
    pause
    exit /b 1
)
