@echo off
rem Double-click to play with the laptop profile (Play-Laptop.ps1). Extra switches pass through, e.g. -LuzVieja
cd /d "%~dp0"
powershell -NoProfile -ExecutionPolicy Bypass -File "%~dp0Play-Laptop.ps1" %*
echo.
echo [Jugar-Laptop] El juego termino (codigo %errorlevel%). Pulsa una tecla para cerrar.
pause >nul
