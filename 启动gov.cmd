@echo off
setlocal
cd /d "%~dp0"
set "EXE=target\release\gov-desktop.exe"
if not exist "%EXE%" (
  echo 未找到已构建的应用，开始构建（首次可能需要几分钟）...
  where bash >nul 2>nul
  if errorlevel 1 (
    echo 需要 Git Bash 才能自动构建。请先运行 scripts\build-app.sh 后再启动。
    pause
    exit /b 1
  )
  bash scripts/build-app.sh
  if errorlevel 1 (
    echo 构建失败，请查看上方输出。
    pause
    exit /b 1
  )
)
start "" "%EXE%"
exit /b 0
