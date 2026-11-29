@echo off
rem Makes ahead, into the driver's cache on disk, the host pipelines earlier runs drew with (victory warm --used),
rem so the first minutes in the world compile less. Needs at least one run of Play-Laptop.ps1 since 2026-11-29
rem (VICTORY_PIPELINE_BOOK=1 writes the list). Safe to stop with Ctrl+C: it goes on where it stopped next time.
cd /d "%~dp0"
rem With the argument nvidia (Precargar-Shaders-Nvidia.cmd): the shaders of Play-Laptop.ps1 -ComoNvidia (NaN scrub on).
if /i "%~1"=="nvidia" set "VICTORY_NAN_SCRUB=1"
if not defined VICTORY_CACHE_DIR set "VICTORY_CACHE_DIR=%LOCALAPPDATA%\VIctory\cache-pareto"
if not exist "target\release\victory.exe" (
  echo [Precargar] Falta target\release\victory.exe: cargo build --release -p victory
  pause
  exit /b 2
)
tasklist /fi "imagename eq victory.exe" | find /i "victory.exe" >nul
if not errorlevel 1 (
  echo [Precargar] El juego ^(o otra precarga^) esta abierto. Cierralo y vuelve a abrir esto: los dos a la vez se quitan el procesador.
  pause
  exit /b 3
)
if not defined VICTORY_GAME_DIR set "VICTORY_GAME_DIR=%USERPROFILE%\Desktop\mi copia de gta6"
rem As VIctory-NVIDIA's preload: first every shader of the game translated into the cache (victory shaders, only reads
rem the game folder), then the pipelines earlier runs drew with made ahead and the loading ones stored in the pipeline
rem library the game loads at its start (victory warm --used --library).
echo [Precargar] Paso 1 de 2: traduciendo todos los shaders del juego. No abras el juego hasta que diga Terminado.
"target\release\victory.exe" shaders "%VICTORY_GAME_DIR%"
echo [Precargar] Paso 2 de 2: armando los pipelines de tus partidas y guardandolos para el arranque.
"target\release\victory.exe" warm --used --library
echo.
echo [Precargar] Terminado (codigo %errorlevel%). Pulsa una tecla para cerrar.
pause >nul
