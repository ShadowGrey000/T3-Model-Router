@echo off
rem T3 Model Router setup. Double-click to install or update. Add -Uninstall to remove.
setlocal
set "PS=%SystemRoot%\System32\WindowsPowerShell\v1.0\powershell.exe"
if exist "%~dp0RouterCli.exe" if exist "%~dp0install.ps1" goto local

set "SETUP=%TEMP%\t3-model-router-setup-%RANDOM%%RANDOM%.ps1"
"%PS%" -NoProfile -ExecutionPolicy Bypass -Command "$ErrorActionPreference='Stop'; $ProgressPreference='SilentlyContinue'; [Net.ServicePointManager]::SecurityProtocol = 'Tls12'; Invoke-WebRequest -UseBasicParsing https://github.com/ShadowGrey000/T3-Model-Router/releases/latest/download/install.ps1 -OutFile $env:SETUP"
if errorlevel 1 goto end
"%PS%" -NoProfile -ExecutionPolicy Bypass -File "%SETUP%" %*
set "CODE=%ERRORLEVEL%"
del "%SETUP%" >nul 2>nul
goto done

:local
"%PS%" -NoProfile -ExecutionPolicy Bypass -File "%~dp0install.ps1" %*
:end
set "CODE=%ERRORLEVEL%"
:done
echo.
if not defined T3_ROUTER_NO_PAUSE pause
exit /b %CODE%
