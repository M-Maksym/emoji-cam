@echo off
chcp 65001 >nul
rem Unregisters the MemeCam virtual camera. Asks for administrator rights.
net session >nul 2>&1
if %errorlevel% neq 0 (
  powershell -NoProfile -Command "Start-Process -Verb RunAs -FilePath '%~f0'"
  exit /b
)
regsvr32 /u /s "%~dp0memecam_cam.dll"
echo Камеру MemeCam видалено.
pause
