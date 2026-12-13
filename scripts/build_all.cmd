@echo off
setlocal
rem Builds the three DLLs and copies them (with example settings) to %LARP_DIR%\bin\mods\.
rem   set LARP_DIR=<your larp folder, the one with bin\larp.exe>
rem   set ONLY_BUILD=1   to build without copying anything.
rem Existing .toml settings in bin\mods are left as they are. Close the game first.
set "ROOT=%~dp0.."

where cargo >nul 2>nul || (echo Rust ^(cargo^) not found: install it from https://rustup.rs & goto fail)

echo [1/4] Building viper_vr...
pushd "%ROOT%\viper_vr" && cargo build --release || goto fail
popd
echo [2/4] Building viper_vr_hud...
pushd "%ROOT%\viper_vr_hud" && cargo build --release || goto fail
popd
echo [3/4] Building viper_vr_host...
pushd "%ROOT%\viper_vr_host" && cargo build --release || goto fail
popd
if defined ONLY_BUILD (echo Built. & goto ok)

if not defined LARP_DIR (echo Set LARP_DIR to your larp folder first. & goto fail)
if not exist "%LARP_DIR%\bin\larp.exe" (echo larp not found in "%LARP_DIR%". & goto fail)
set "MODS=%LARP_DIR%\bin\mods"
echo [4/4] Copying to "%MODS%"...
if not exist "%MODS%" mkdir "%MODS%"
copy /y "%ROOT%\viper_vr\target\x86_64-pc-windows-msvc\release\viper_vr.dll" "%MODS%\" >nul || goto copyfail
copy /y "%ROOT%\viper_vr_hud\target\x86_64-pc-windows-msvc\release\viper_vr_hud.dll" "%MODS%\" >nul || goto copyfail
copy /y "%ROOT%\viper_vr_host\target\release\viper_vr_host.dll" "%MODS%\" >nul || goto copyfail
for %%T in (viper_vr\viper_vr.toml viper_vr_hud\viper_vr_hud.toml viper_vr_host\viper_vr_host.toml) do (
  if not exist "%MODS%\%%~nxT" copy "%ROOT%\%%T" "%MODS%\" >nul
)
echo Done. larp loads them the next time the game starts.
echo In game: Numpad0 = VR on/off, Numpad5 = recenter, Ctrl+Alt+M = VR menu.
goto ok

:copyfail
echo Copy failed: close the game and try again.
goto fail
:ok
if not defined NOPAUSE pause
exit /b 0
:fail
if not defined NOPAUSE pause
exit /b 1
