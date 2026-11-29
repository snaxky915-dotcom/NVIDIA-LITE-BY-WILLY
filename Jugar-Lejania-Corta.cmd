@echo off
rem Prueba de distancia: dibuja menos objetos lejanos y menos hierba (ajustes del propio juego). Se quita con Jugar-Laptop.cmd.
powershell -NoProfile -ExecutionPolicy Bypass -File "%~dp0Play-Laptop.ps1" -Lejania corta %*
pause
