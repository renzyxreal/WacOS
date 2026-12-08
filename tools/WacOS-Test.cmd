@echo off
setlocal DisableDelayedExpansion
if not "%~1"=="" goto image
cls
echo WacOS Test - all changes
echo [1] Start WacOS (replace running shell)
echo [2] Bluetooth panel
echo [3] Quick Look + Live Text
echo [4] System Settings
echo [0] Exit
choice /c 12340 /n /m "Choose: "
if errorlevel 5 exit /b
if errorlevel 4 goto settings
if errorlevel 3 goto quicklook
if errorlevel 2 goto bluetooth
start "" "%~dp0bin\WacOSShell.exe" --replace-shell
exit /b
:settings
start "" "%~dp0bin\WacOSSettings.exe" --nova-janela --pagina=geral
exit /b
:bluetooth
start "" "%~dp0bin\WacOSShell.exe" --bluetooth-panel
exit /b
:quicklook
start "" "%~dp0bin\WacOSShell.exe" "--quick-look=%~dp0bin\sample.png"
exit /b
:image
start "" "%~dp0bin\WacOSShell.exe" "--quick-look=%~f1"
