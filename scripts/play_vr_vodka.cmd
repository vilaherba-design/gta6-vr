@echo off
setlocal
rem Starts GTA VI with VODKA (a larp fork) and the VR mod (installed in %VODKA_DIR%\mods).
rem   set VODKA_DIR=<your VODKA folder, the one with vodka.exe or vodka-continued.exe>
rem   set GTA6_DIR=<your game folder, the one with game_scarlett_master.exe>
rem For VR: no frame generation, no F7 first-person view. The HUD goes on its own panel by itself.

if not defined VODKA_DIR (echo Set VODKA_DIR first. & goto fail)
if not defined GTA6_DIR (echo Set GTA6_DIR first. & goto fail)
set "VODKA_EXE=%VODKA_DIR%\vodka-continued.exe"
if not exist "%VODKA_EXE%" set "VODKA_EXE=%VODKA_DIR%\vodka.exe"
if not exist "%VODKA_EXE%" (echo Neither vodka-continued.exe nor vodka.exe found in "%VODKA_DIR%". & goto fail)
if not exist "%GTA6_DIR%\game_scarlett_master.exe" (echo game_scarlett_master.exe not found in "%GTA6_DIR%". & goto fail)
if not exist "%VODKA_DIR%\mods\vivr_host.dll" (
  echo Warning: no vivr_host.dll in "%VODKA_DIR%\mods": nothing will show in the headset.
)

if exist "%VODKA_DIR%\dlss" set "LARP_DLSS_PATH=%VODKA_DIR%\dlss"
set "LARP_FRAME_RATE=60"
set "LARP_DS_TRIGGERS=1"
set "LARP_PROMPTS=xbox"
rem Pads through XInput: with SDL3.dll the Quest controllers do nothing (VODKA 0.7.7 or newer).
set "LARP_SDL=0"
set "LARP_TRAINER=1"
rem No generated frames in VR.
set "LARP_FRAME_GENERATION=off"
set "LARP_MFG_UNLOCKER=0"
rem VODKA effects that get in the way in VR: depth of field, aim vignette, dark edges, heat haze.
rem (The first launch re-translates a few shaders.)
set "LARP_DEPTH_OF_FIELD=0"
set "LARP_AIM_VIGNETTE=0"
set "LARP_DARK_EDGES=0"
set "LARP_HEAT_HAZE=0"
rem DLSS balanced (0.58 of the output) only while playing in VR; your settings stay as they are.
if not defined LARP_UPSCALER_SCALE set "LARP_UPSCALER_SCALE=0.58"

echo The first launch translates all the shaders: it takes a while.
cd /d "%GTA6_DIR%"
"%VODKA_EXE%" run "%GTA6_DIR%\game_scarlett_master.exe" --execute -- -skipToIIS
echo Exit code: %errorlevel%
if not defined NOPAUSE pause
exit /b 0
:fail
if not defined NOPAUSE pause
exit /b 1
