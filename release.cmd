@echo off
chcp 65001 >nul
powershell -NoProfile -ExecutionPolicy Bypass -File "%~dp0release.ps1" %*
set "EC=%ERRORLEVEL%"
echo %CMDCMDLINE% | find /i "/c" >nul && pause
exit /b %EC%
