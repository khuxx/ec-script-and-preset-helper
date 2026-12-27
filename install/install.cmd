@echo off
rem Puts the helper into EffectCraft's settings folder: %APPDATA%\EffectCraft\helpers. No administrator rights needed.
setlocal
set "NAME=effectcraft-helper-script.exe"
set "TO=%APPDATA%\EffectCraft\helpers"
if defined EFFECTCRAFT_CONFIG_DIR set "TO=%EFFECTCRAFT_CONFIG_DIR%\helpers"
if not exist "%~dp0%NAME%" (
  echo %NAME% is not in this folder. Unzip the whole download first, then start install.cmd again.
  goto failed
)
if not exist "%TO%" mkdir "%TO%"
copy /y "%~dp0%NAME%" "%TO%\%NAME%" >nul
if errorlevel 1 (
  echo Could not copy the helper. Close EffectCraft and start install.cmd again.
  goto failed
)
echo Installed in %TO%
echo Now start EffectCraft and choose Effect - Scan for Effect Helpers.
if not defined CI pause
exit /b 0
:failed
if not defined CI pause
exit /b 1
