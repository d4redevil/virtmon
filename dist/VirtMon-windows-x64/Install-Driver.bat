@echo off
title VirtMon Installer
powershell -NoProfile -ExecutionPolicy Bypass -File "%~dp0install-driver.ps1" -DriverDir "%~dp0driver"
pause
