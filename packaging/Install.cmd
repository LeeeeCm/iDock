@echo off
powershell.exe -NoProfile -File "%~dp0Install-iDock.ps1"
if errorlevel 1 pause
