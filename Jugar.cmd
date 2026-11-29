@echo off
rem VIctory LITE en esta laptop: el unico archivo para jugar (doble clic).
rem La primera vez con una version nueva precarga los shaders sola y luego abre el juego.
rem Opciones (desde PowerShell: .\Jugar.cmd -Opcion):
rem   -Lejania media / -Lejania corta   menos objetos lejanos (mas FPS)
rem   -EfectosCompletos                 mas efectos de luz (mas lento)
rem   -LuzAnterior                      la imagen de antes
rem   -Mode calidad                     escena mas nitida (mas lento)
rem   -Precargar                        repetir la precarga
powershell -NoProfile -ExecutionPolicy Bypass -File "%~dp0Play-Laptop.ps1" %*
pause