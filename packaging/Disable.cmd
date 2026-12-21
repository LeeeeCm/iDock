@echo off
powershell.exe -NoProfile -File "%~dp0Install-iDock.ps1" -Remove
if errorlevel 1 pause
