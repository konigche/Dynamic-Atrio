@echo off
rem Dynamic Atrio: avisos de Windows en la isla (tools/avisos-windows.ps1).
powershell -NoProfile -ExecutionPolicy Bypass -File "%~dp0avisos-windows.ps1" %*
pause
