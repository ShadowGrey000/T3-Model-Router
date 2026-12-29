@echo off
rem Double-click for setup, or pass -Remove or -CleanInstall and -Keep All, Data, History or None.
setlocal
set "PS=%SystemRoot%\System32\WindowsPowerShell\v1.0\powershell.exe"
rem Started from PowerShell 7, this would load the wrong modules. Windows PowerShell sets its own.
set "PSModulePath="
set "SETUP=%~dp0install.ps1"
if exist "%~dp0RouterCli.exe" if exist "%SETUP%" goto run
if exist "%~dp0T3-Model-Router-Windows-x64.zip" if exist "%~dp0T3-Model-Router-Windows-x64.zip.sha256" if exist "%SETUP%" goto run

set "SETUP=%TEMP%\t3-model-router-setup-%RANDOM%%RANDOM%.ps1"
"%PS%" -NoProfile -ExecutionPolicy Bypass -Command "$ErrorActionPreference='Stop'; $ProgressPreference='SilentlyContinue'; [Net.ServicePointManager]::SecurityProtocol = 'Tls12'; Invoke-WebRequest -UseBasicParsing https://github.com/ShadowGrey000/T3-Model-Router/releases/latest/download/install.ps1 -OutFile $env:SETUP"
if errorlevel 1 (
    if not defined T3_ROUTER_NO_PAUSE pause
    exit /b 1
)

:run
rem Setup can replace or remove this file. Windows reads a whole block before running it,
rem and (goto) leaves the script without reading it again.
(
    "%PS%" -NoProfile -ExecutionPolicy Bypass -File "%SETUP%" %* && (
        if not "%SETUP%"=="%~dp0install.ps1" del "%SETUP%" >nul 2>nul
        if not defined T3_ROUTER_NO_PAUSE pause
        (goto) 2>nul & "%SystemRoot%\System32\cmd.exe" /d /c exit 0
    ) || (
        if not "%SETUP%"=="%~dp0install.ps1" del "%SETUP%" >nul 2>nul
        if not defined T3_ROUTER_NO_PAUSE pause
        (goto) 2>nul & "%SystemRoot%\System32\cmd.exe" /d /c exit 1
    )
)
