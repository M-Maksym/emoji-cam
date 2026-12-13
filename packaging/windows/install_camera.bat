@echo off
chcp 65001 >nul
rem Registers the MemeCam virtual camera (DirectShow filter). Asks for administrator rights.
net session >nul 2>&1
if %errorlevel% neq 0 (
  powershell -NoProfile -Command "Start-Process -Verb RunAs -FilePath '%~f0'"
  exit /b
)
regsvr32 /s "%~dp0memecam_cam.dll"
if %errorlevel% neq 0 (
  echo Не вдалося зареєструвати memecam_cam.dll
  pause
  exit /b 1
)
echo Камеру MemeCam встановлено. Перезапустіть браузер і виберіть MemeCam у налаштуваннях Meet.
pause
