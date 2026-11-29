@echo off
rem La imagen como VIctory-NVIDIA (sin manchas negras al cargar, sin manchas de color, luz simple) con nuestra memoria y velocidad.
rem La primera vez carga lento: traduce los shaders de nuevo. Se quita con Jugar-Laptop.cmd.
powershell -NoProfile -ExecutionPolicy Bypass -File "%~dp0Play-Laptop.ps1" -ComoNvidia %*
pause
