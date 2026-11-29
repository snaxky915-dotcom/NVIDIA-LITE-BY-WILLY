@echo off
rem Makes ahead, into the driver's cache on disk, the host pipelines earlier runs drew with (victory warm --used),
rem so the first minutes in the world compile less. Needs at least one run of Play-Laptop.ps1 since 2026-11-29
rem (VICTORY_PIPELINE_BOOK=1 writes the list). Safe to stop with Ctrl+C: it goes on where it stopped next time.
cd /d "%~dp0"
if not defined VICTORY_CACHE_DIR set "VICTORY_CACHE_DIR=%LOCALAPPDATA%\VIctory\cache-pareto"
if not exist "target\release\victory.exe" (
  echo [Precargar] Falta target\release\victory.exe: cargo build --release -p victory
  pause
  exit /b 2
)
"target\release\victory.exe" warm --used
echo.
echo [Precargar] Terminado (codigo %errorlevel%). Pulsa una tecla para cerrar.
pause >nul
