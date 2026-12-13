@echo off
setlocal
rem Starts GTA VI with larp and the VR mod (installed in %LARP_DIR%\bin\mods).
rem   set LARP_DIR=<your larp folder, the one with bin\larp.exe>
rem   set GTA6_DIR=<your game folder, the one with game_scarlett_master.exe>
rem   set LARP_EXE=<another larp build in bin\, optional>
rem Sets the same variables as larp's bin\launch.ps1 (shader cache, saves, DLSS/FSR), then runs
rem the game with larp. For VR: larp's frame generation OFF (F10) and no F7 first-person view.

if not defined LARP_DIR (echo Set LARP_DIR first. & goto fail)
if not defined GTA6_DIR (echo Set GTA6_DIR first. & goto fail)
if not defined LARP_EXE set "LARP_EXE=larp.exe"
if not exist "%LARP_DIR%\bin\%LARP_EXE%" (echo "%LARP_EXE%" not found in "%LARP_DIR%\bin". & goto fail)
if not exist "%GTA6_DIR%\game_scarlett_master.exe" (echo game_scarlett_master.exe not found in "%GTA6_DIR%". & goto fail)
if not exist "%LARP_DIR%\bin\mods\viper_vr_host.dll" (
  echo Warning: no viper_vr_host.dll in "%LARP_DIR%\bin\mods": nothing will show in the headset.
)

set "LARP_CACHE_DIR=%LARP_DIR%\cache"
set "LARP_DATA_DIR=%LARP_DIR%\data"
set "LARP_FRAME_RATE=60"
set "LARP_DLSS_PATH=%LARP_DIR%\bin\dlss"
set "LARP_FSR_PATH=%LARP_DIR%\bin\fsr"
set "LARP_DS_TRIGGERS=1"
set "LARP_PROMPTS=auto"
set "LARP_TRAINER=1"
rem Frame generation stays off in VR: don't let larp turn on an MFG unlocker by itself.
set "LARP_MFG_UNLOCKER=0"

cd /d "%GTA6_DIR%"
"%LARP_DIR%\bin\%LARP_EXE%" run "%GTA6_DIR%\game_scarlett_master.exe" --execute -- -skipToIIS
echo Exit code: %errorlevel%
if not defined NOPAUSE pause
exit /b 0
:fail
if not defined NOPAUSE pause
exit /b 1
