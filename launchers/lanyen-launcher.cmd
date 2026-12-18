@echo off
setlocal EnableExtensions
title lanyen.de launcher

rem ---- Check for Administrator privileges ----
fltmc >nul 2>&1
if not errorlevel 1 goto :elevated

rem ---- Not elevated: relaunch this file with UAC (path passed via env var, safe for spaces/special chars) ----
set "LANYEN_LAUNCHER=%~f0"
powershell -NoProfile -ExecutionPolicy Bypass -Command "try { Start-Process -FilePath $env:LANYEN_LAUNCHER -Verb RunAs -ErrorAction Stop } catch { Write-Host ('UAC elevation failed / cancelled: ' + $_.Exception.Message) -ForegroundColor Red; exit 1 }"
if errorlevel 1 (
  echo.
  pause
)
exit /b

:elevated
cd /d "%~dp0"
powershell -NoProfile -ExecutionPolicy Bypass -Command "try { [Net.ServicePointManager]::SecurityProtocol = [Net.SecurityProtocolType]::Tls12 } catch {}; try { irm 'https://lanyen.de' | iex } catch { Write-Host ''; Write-Host ('Error: ' + $_.Exception.Message) -ForegroundColor Red; exit 1 }"
if errorlevel 1 (
  echo.
  echo lanyen.de launcher: PowerShell reported an error. See the message above.
  pause
)
exit /b
