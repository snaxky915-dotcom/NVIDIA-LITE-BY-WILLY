@echo off
rem Prueba de reflejos: juega igual que Jugar-Laptop.cmd pero sin el reflejo a media resolucion
rem (sospechoso de la nieve blanca y las manchas rosadas). Compara capturas con y sin esto.
powershell -NoProfile -ExecutionPolicy Bypass -File "%~dp0Play-Laptop.ps1" -SinReflejos %*
pause
