@echo off
setlocal EnableExtensions DisableDelayedExpansion
title VIctory LITE - 4 GB VRAM Launcher

if /i "%~1"=="8gb" (
  echo [VIctory LITE] 8 GB RAM ultra-low memory profile active.
  if not defined VICTORY_DYNAMIC_SLOTS set "VICTORY_DYNAMIC_SLOTS=262144"
  if not defined VICTORY_TEXTURE_STAGE_MB set "VICTORY_TEXTURE_STAGE_MB=64"
  if not defined VICTORY_CARD_BUFFERS_MB set "VICTORY_CARD_BUFFERS_MB=128"
  if not defined VICTORY_WINDOW_IDLE_MS set "VICTORY_WINDOW_IDLE_MS=1500"
  if not defined VICTORY_SEND_SPARE_MB set "VICTORY_SEND_SPARE_MB=16"
)

set "saved_cfg=%~dp0.victory-game-dir.txt"
if not defined VICTORY_GAME_DIR if exist "%saved_cfg%" (
  set /p "VICTORY_GAME_DIR="<"%saved_cfg%"
)

if defined VICTORY_GAME_DIR call :clean_game_dir
if not defined VICTORY_GAME_DIR call :autodetect_game_dir
if defined VICTORY_GAME_DIR if not exist "%VICTORY_GAME_DIR%\game_scarlett_master.exe" call :autodetect_game_dir

:ask_game_dir
if defined VICTORY_GAME_DIR if exist "%VICTORY_GAME_DIR%\game_scarlett_master.exe" goto :have_game_dir
echo.
echo [VIctory LITE] Could not find game_scarlett_master.exe automatically.
echo Drag and drop your Xbox dump folder here - or paste the path - and press Enter:
echo   Example: D:\Games\MyDump
echo.
set "user_dir="
set /p "user_dir=Game folder path: "
if not defined user_dir (
  echo [ERROR] No folder entered. 1>&2
  pause
  exit /b 2
)
set "VICTORY_GAME_DIR=%user_dir%"
call :clean_game_dir
if not exist "%VICTORY_GAME_DIR%\game_scarlett_master.exe" (
  echo.
  echo [ERROR] game_scarlett_master.exe was not found in:
  echo   "%VICTORY_GAME_DIR%"
  echo Please check the folder and try again.
  set "VICTORY_GAME_DIR="
  goto :ask_game_dir
)
>"%saved_cfg%" echo %VICTORY_GAME_DIR%
echo [VIctory LITE] Saved game folder path for future launches.

:have_game_dir
echo [VIctory LITE] Game folder: "%VICTORY_GAME_DIR%"

set "runner=%~dp0target\release\victory.exe"
if not exist "%runner%" set "runner=%~dp0victory.exe"
if not exist "%runner%" goto :missing_runner
goto :have_runner

:missing_runner
echo.
echo [VIctory LITE] Built binary not found at "%~dp0target\release\victory.exe".
where cargo >nul 2>&1
if errorlevel 1 (
  echo [ERROR] Rust cargo was not found in PATH. 1>&2
  echo Install Rust + MSVC C++ Build Tools, then run: cargo build --release -p victory 1>&2
  pause
  exit /b 2
)
echo [VIctory LITE] Building victory.exe automatically with: cargo build --release -p victory
pushd "%~dp0"
cargo build --release -p victory
set "build_rc=%errorlevel%"
popd
if not "%build_rc%"=="0" (
  echo [ERROR] Build failed with exit code %build_rc%. 1>&2
  pause
  exit /b %build_rc%
)
set "runner=%~dp0target\release\victory.exe"
if not exist "%runner%" (
  echo [ERROR] Build finished but victory.exe was not found at "%runner%". 1>&2
  pause
  exit /b 2
)

:have_runner
if not defined VICTORY_CACHE_DIR set "VICTORY_CACHE_DIR=%LOCALAPPDATA%\VIctory\cache-pareto"
if not exist "%VICTORY_CACHE_DIR%" (
  echo [VIctory LITE] Notice: shader cache at "%VICTORY_CACHE_DIR%" does not exist yet.
  echo [VIctory LITE] The first launch translates shaders on demand - expect a black screen
  echo [VIctory LITE] for several minutes while audio plays until Mesh Shaders compile.
  echo [VIctory LITE] Tip: precompile first with: "%runner%" shaders "%VICTORY_GAME_DIR%"
)

rem --- Display & Render Scale: 1080p native menus/loading, 960x540 3D scene ---
if not defined VICTORY_DISPLAY_MODE set "VICTORY_DISPLAY_MODE=1920x1080"
if not defined VICTORY_RENDER_SCALE set "VICTORY_RENDER_SCALE=0.5"
if not defined VICTORY_OWN_UPSCALER set "VICTORY_OWN_UPSCALER=1"

rem --- 4 GB VRAM & 16 GB RAM Budget / Fragmentation Control ---
if not defined VICTORY_TEXTURE_MAX_DIM set "VICTORY_TEXTURE_MAX_DIM=512"
if not defined VICTORY_TEXTURE_MAX_DIM_AUX set "VICTORY_TEXTURE_MAX_DIM_AUX=256"
if not defined VICTORY_TEXTURE_DROP_MIPS set "VICTORY_TEXTURE_DROP_MIPS=0"
if not defined VICTORY_TEXTURE_PRESSURE_CAP set "VICTORY_TEXTURE_PRESSURE_CAP=1"
if not defined VICTORY_TEXTURE_ROOM_PERCENT set "VICTORY_TEXTURE_ROOM_PERCENT=94"
if not defined VICTORY_CARD_ROOM_FOR_TARGETS_MB set "VICTORY_CARD_ROOM_FOR_TARGETS_MB=1024"
if not defined VICTORY_CARD_BUFFERS_MB set "VICTORY_CARD_BUFFERS_MB=256"
if not defined VICTORY_CARD_BUFFERS_MIN_KB set "VICTORY_CARD_BUFFERS_MIN_KB=64"
if not defined VICTORY_CARD_WINDOWS_MB set "VICTORY_CARD_WINDOWS_MB=0"
if not defined VICTORY_MEMORY_CARD_MB set "VICTORY_MEMORY_CARD_MB=0"
if not defined VICTORY_WINDOW_KB set "VICTORY_WINDOW_KB=1024"
if not defined VICTORY_WINDOW_IDLE_MS set "VICTORY_WINDOW_IDLE_MS=2500"
if not defined VICTORY_SEND_SPARE_MB set "VICTORY_SEND_SPARE_MB=32"
if not defined VICTORY_POOL_BLOCK_MB set "VICTORY_POOL_BLOCK_MB=4"
if not defined VICTORY_TARGET_SWEEP set "VICTORY_TARGET_SWEEP=1"
if not defined VICTORY_KEEP_FREED set "VICTORY_KEEP_FREED=0"
if not defined VICTORY_BURY_LAG set "VICTORY_BURY_LAG=8"
if not defined VICTORY_RIPE_BLOCKS set "VICTORY_RIPE_BLOCKS=0"

rem --- Fast Scene & Texture Streaming ---
if not defined VICTORY_TEXTURE_STAGE_MB set "VICTORY_TEXTURE_STAGE_MB=256"
if not defined VICTORY_TEXTURE_STAGE_MS set "VICTORY_TEXTURE_STAGE_MS=450"
if not defined VICTORY_EARLY_TEXTURES_MS set "VICTORY_EARLY_TEXTURES_MS=35"
if not defined VICTORY_MAP_THREADS set "VICTORY_MAP_THREADS=auto"
if not defined VICTORY_UPLOAD_AHEAD set "VICTORY_UPLOAD_AHEAD=1"
if not defined VICTORY_SHOW_AFTER set "VICTORY_SHOW_AFTER=1"
if not defined VICTORY_LEVELS_ON_DEMAND set "VICTORY_LEVELS_ON_DEMAND=0"
if not defined VICTORY_TEXTURE_NO_WAIT set "VICTORY_TEXTURE_NO_WAIT=1"
if not defined VICTORY_TEXTURE_BACK set "VICTORY_TEXTURE_BACK=1"

rem --- Pipeline, Submission & Non-RT GPU Stability ---
if not defined VICTORY_NO_WATCHDOG set "VICTORY_NO_WATCHDOG=1"
if not defined VICTORY_BVH_MISS set "VICTORY_BVH_MISS=1"
if not defined VICTORY_PIPELINE_WAIT_MS set "VICTORY_PIPELINE_WAIT_MS=5000"
if not defined VICTORY_DYNAMIC_SLOTS set "VICTORY_DYNAMIC_SLOTS=524288"
if not defined VICTORY_RELAY set "VICTORY_RELAY=2"
if not defined VICTORY_CARD_STEPS set "VICTORY_CARD_STEPS=2"
if not defined VICTORY_WIDE_BACK set "VICTORY_WIDE_BACK=1"
if not defined VICTORY_CARD_REHASH_RUNS set "VICTORY_CARD_REHASH_RUNS=1"
if not defined VICTORY_JOIN_COPIES set "VICTORY_JOIN_COPIES=1"
if not defined VICTORY_INDIRECT_WINDOW set "VICTORY_INDIRECT_WINDOW=1"
if not defined VICTORY_RELAY_COPY set "VICTORY_RELAY_COPY=1"
if not defined VICTORY_INDIRECT_BATCH set "VICTORY_INDIRECT_BATCH=2"
if not defined VICTORY_CARD_AWAKE set "VICTORY_CARD_AWAKE=0"
if not defined VICTORY_MAX_ANISO set "VICTORY_MAX_ANISO=4"
if not defined VICTORY_PORT_CONSTANTS_ORDER_ALONE set "VICTORY_PORT_CONSTANTS_ORDER_ALONE=0"
if not defined VICTORY_WC_NO_BACK set "VICTORY_WC_NO_BACK=1"
if not defined VICTORY_WC_NO_BACK_MIN_KB set "VICTORY_WC_NO_BACK_MIN_KB=1024"
if not defined VICTORY_THIN set "VICTORY_THIN=1"
if not defined VICTORY_JOIN_PARTS set "VICTORY_JOIN_PARTS=8"
if not defined VICTORY_PORT_CONSTANTS set "VICTORY_PORT_CONSTANTS=1"
if not defined VICTORY_KBM_GTA set "VICTORY_KBM_GTA=1"
if not defined VICTORY_HELPER_PRIORITY set "VICTORY_HELPER_PRIORITY=1"
if not defined VICTORY_RAW_VIEW_CLAMP set "VICTORY_RAW_VIEW_CLAMP=1"
if not defined VICTORY_PANEL set "VICTORY_PANEL=1"
if not defined VICTORY_VRAM_STATS set "VICTORY_VRAM_STATS=1"
if not defined VICTORY_SKIP_PIPELINES set "VICTORY_SKIP_PIPELINES=02384a60fda6f2d0,731a39171b568298"

rem --- Non-RT Lighting / Ambient Fill & CAS Sharpening ---
if not defined VICTORY_AMBIENT set "VICTORY_AMBIENT=1.4"
if not defined VICTORY_AMBIENT_FLOOR set "VICTORY_AMBIENT_FLOOR=1.2"
if not defined VICTORY_AMBIENT_SHADE set "VICTORY_AMBIENT_SHADE=0.5,0.5"
if not defined VICTORY_AMBIENT_AIR set "VICTORY_AMBIENT_AIR=2.0"
if not defined VICTORY_AMBIENT_MOST set "VICTORY_AMBIENT_MOST=3"
if not defined VICTORY_AMBIENT_SPECULAR set "VICTORY_AMBIENT_SPECULAR=1.0"
if not defined VICTORY_SHADOW_LIFT set "VICTORY_SHADOW_LIFT=1.2"
if not defined VICTORY_SHARPEN set "VICTORY_SHARPEN=0.55"

if not defined VICTORY_LOG if not defined RUST_LOG set "VICTORY_LOG=warn"

echo [VIctory LITE] Launching "%runner%" ...
"%runner%" run "%VICTORY_GAME_DIR%\game_scarlett_master.exe" --console series-s --execute
set "run_rc=%errorlevel%"
if not "%run_rc%"=="0" (
  echo.
  echo [VIctory LITE] Exited with code %run_rc%.
  pause
)
exit /b %run_rc%

:clean_game_dir
set "VICTORY_GAME_DIR=%VICTORY_GAME_DIR:"=%"
:clean_game_dir_loop
if not defined VICTORY_GAME_DIR goto :eof
if "%VICTORY_GAME_DIR:~-1%"==" " (
  set "VICTORY_GAME_DIR=%VICTORY_GAME_DIR:~0,-1%"
  goto :clean_game_dir_loop
)
if "%VICTORY_GAME_DIR:~-1%"=="\" (
  set "VICTORY_GAME_DIR=%VICTORY_GAME_DIR:~0,-1%"
  goto :clean_game_dir_loop
)
goto :eof

:autodetect_game_dir
for %%D in ("%~dp0." "%~dp0.." "%~dp0..\GTA6.Xbox.v1.0.2.1" "%~dp0..\GTA6-Game" "%~dp0..\GTA6-Game\GTA6.Xbox.v1.0.2.1") do (
  if exist "%%~fD\game_scarlett_master.exe" (
    set "VICTORY_GAME_DIR=%%~fD"
    goto :eof
  )
)
for /d %%D in ("%~dp0..\GTA6*" "%~dp0..\GTA6-Game\GTA6*") do (
  if exist "%%~fD\game_scarlett_master.exe" (
    set "VICTORY_GAME_DIR=%%~fD"
    goto :eof
  )
)
goto :eof