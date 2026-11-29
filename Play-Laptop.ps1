# VIctory LITE on this laptop (RTX 4050 Laptop 6 GB, i7-12650H, 16 GB RAM). Runs Play-4GB-VRAM.cmd unchanged,
# with the game folder set, a log that keeps the frame-rate line, and system checks. ASCII only (PowerShell 5).
#   powershell -ExecutionPolicy Bypass -File .\Play-Laptop.ps1
#   ... -Mode calidad                              sharper textures, slightly larger scene (slower)
#   ... -More 'VICTORY_TEXTURE_MAX_DIM=1024;VICTORY_X=1'   add or override VICTORY_ switches (text works with -File;
#                                                  a hashtable @{...} only with & .\Play-Laptop.ps1)
#   ... -SinReflejos    without the layer's reflection stand-in (snow / pink patches test)
#   ... -Mostrar        print the settings and exit without starting the game
#   ... -Lejania corta  shorter draw distance (game's lodScale / grassLod / smallCullThreshold); media; normal = default
#   ... -SinNieve       game's manualMipBias -1.5 -> 0 (white specks test)
#   (default) picture as VIctory-NVIDIA (NaN scrub, no reflection stand-in, plain ambient, no lift/CAS); -LuzAnterior: before
#   ... -EfectosCompletos  only VIctory-NVIDIA's 2 pipelines left out (fuller light, ~30% more card time)
param(
    # Default: "mi copia de gta6" on this user's Desktop; any other dump with -GameDir "<folder>".
    [string]$GameDir = (Join-Path ([Environment]::GetFolderPath('Desktop')) 'mi copia de gta6'),
    # The game's own motion blur (its settings.xml in the save data, not the dump): off unless -MotionBlur.
    [switch]$MotionBlur,
    # Lighting of the laptop runs before the upstream v5.1/v5.2 lighting: -LuzVieja.
    [switch]$LuzVieja,
    # A hashtable, or text 'NAME=value;NAME=value' (powershell -File passes only text).
    [object]$More = @{},
    # Test: the reflection stand-in off (VICTORY_AMBIENT_SPECULAR=0).
    [switch]$SinReflejos,
    # Print what would be set and exit.
    [switch]$Mostrar,
    # Draw distance through the game's own settings.xml: normal (game default), media, corta (fewer far objects and grass = fewer draws).
    [ValidateSet('normal', 'media', 'corta')][string]$Lejania = 'normal',
    # Test for the white specks: the game's texture sharpening (manualMipBias -1.5) back to 0.
    [switch]$SinNieve,
    # Picture as VIctory-NVIDIA v2026.11.29.01 sets it (apps\victory\src\play.rs): NaN scrub (no black blobs at loads),
    # no reflection stand-in (green/purple patches), ambient 0.8 / air 1 and nothing else, no shadow lift or CAS.
    [switch]$ComoNvidia,
    # The picture of the runs before 2026-11-29 10:00 (upstream lighting with shadow lift and CAS).
    [switch]$LuzAnterior,
    # Leave out only VIctory-NVIDIA's two pipelines instead of Play-4GB-VRAM.cmd's 48.
    [switch]$EfectosCompletos,
    # Preload (as VIctory-NVIDIA's first start): before the game, every shader translated and the loading pipelines stored
    # in the library the game loads, once per victory.exe build and shader setting. -Precargar: again now; -SinPrecarga: skip.
    [switch]$Precargar,
    [switch]$SinPrecarga,
    [ValidateSet('rendimiento', 'calidad')][string]$Mode = 'rendimiento',
    # Samples the busiest threads' stacks every 20 ms from 5 to 15 minutes in (past the load, in the world) (VICTORY_PROFILE), into
    # logs\profile-<time>.txt, to find where the ~50 ms of CPU "preparing" per frame goes. Costs a few fps meanwhile.
    [switch]$Perfil
)
Set-Location $PSScriptRoot
if ($More -is [string]) {
    $text = $More; $More = @{}
    foreach ($pair in ($text -split '[;,]')) {
        $kv = $pair.Trim() -split '=', 2
        if ($kv.Count -ne 2 -or $kv[0].Trim() -notmatch '^VICTORY_\w+$') { Write-Host "-More: no entiendo '$pair' (formato NOMBRE=valor;NOMBRE=valor)" -ForegroundColor Red; exit 2 }
        $More[$kv[0].Trim()] = $kv[1].Trim()
    }
} elseif ($More -isnot [hashtable]) { Write-Host '-More: usa texto NOMBRE=valor;NOMBRE=valor' -ForegroundColor Red; exit 2 }
if ($SinReflejos) { $More['VICTORY_AMBIENT_SPECULAR'] = '0' }
if (-not (Test-Path (Join-Path $GameDir 'game_scarlett_master.exe'))) { Write-Host "No game_scarlett_master.exe in $GameDir" -ForegroundColor Red; exit 2 }
if (-not (Test-Path 'target\release\victory.exe')) { Write-Host 'Build first: cargo build --release -p victory' -ForegroundColor Red; exit 2 }

# Another victory.exe (a game left open, or Precargar-Shaders.cmd still making pipelines with 10 processes)
# takes the CPU this game needs: run 034203 was slower than the ones before it, with the preload's last
# pipelines written 37 s after the game closed.
if (-not $Mostrar -and (Get-Process victory -ErrorAction SilentlyContinue)) {
    Write-Host 'Ya hay un victory.exe abierto (el juego o la precarga de shaders). Espera a que termine o cierralo, y vuelve a abrir.' -ForegroundColor Red
    exit 3
}
# Checks (warnings only)
$freeGB = [math]::Round((Get-CimInstance Win32_OperatingSystem).FreePhysicalMemory / 1MB, 1)
$heavy = @(Get-Process -ErrorAction SilentlyContinue | Where-Object { $_.Name -match '^(Discord|brave|chrome|msedge|firefox|opera|WhatsApp.*|Spotify|steamwebhelper|Teams|ms-teams)$' } |
    Group-Object Name | ForEach-Object { [pscustomobject]@{ Name = $_.Name; MB = [int](($_.Group | Measure-Object WorkingSet64 -Sum).Sum / 1MB) } } | Where-Object { $_.MB -ge 150 })
if ($heavy) { Write-Warning ('Cierra antes de jugar: ' + (($heavy | ForEach-Object { "$($_.Name) ($($_.MB) MB)" }) -join ', ') + ". RAM libre: $freeGB GB.") }
# The game and the layer want ~14-16 GB of this laptop's 15.7 (commit 16-17.6 GB in play): with the
# RAM full, Windows takes pages from the game mid-play (worst frames 300-800 ms, falls to 3 fps). So
# before the start the other programs' memory goes to the page file now, once (EmptyWorkingSet: they
# keep running and take back what they touch). Off: -More 'VICTORY_LAUNCH_TRIM=0'
if (-not $Mostrar -and $More['VICTORY_LAUNCH_TRIM'] -ne '0') {
    try {
        Add-Type -Namespace VLite -Name Psapi -MemberDefinition '[DllImport("psapi.dll")] public static extern bool EmptyWorkingSet(IntPtr h);' -ErrorAction Stop
        $before = (Get-CimInstance Win32_OperatingSystem).FreePhysicalMemory
        foreach ($p in Get-Process -ErrorAction SilentlyContinue) {
            if ($p.Id -eq $PID -or $p.SessionId -eq 0) { continue }
            try { [void][VLite.Psapi]::EmptyWorkingSet($p.Handle) } catch {}
        }
        $after = (Get-CimInstance Win32_OperatingSystem).FreePhysicalMemory
        Write-Host ("RAM liberada de otros programas: {0:N1} GB (libre ahora {1:N1} GB)" -f (($after - $before) / 1MB), ($after / 1MB)) -ForegroundColor Cyan
    } catch { Write-Host "No se pudo liberar RAM de otros programas: $_" -ForegroundColor DarkYellow }
}
try {
    foreach ($d in @(Get-CimInstance Win32_PageFileUsage -ErrorAction Stop | ForEach-Object { $_.Name.Substring(0, 1) })) {
        $disk = Get-Partition -DriveLetter $d -ErrorAction Stop | Get-Disk -ErrorAction Stop
        if ((Get-PhysicalDisk | Where-Object { $_.DeviceId -eq [string]$disk.Number }).MediaType -eq 'HDD') {
            Write-Warning "Pagefile en disco duro ($d`:). Este fork pide 24-32 GB de pagefile en SSD: Win+R sysdm.cpl > Opciones avanzadas > Rendimiento > Configuracion > Opciones avanzadas > Memoria virtual."
        }
    }
} catch {}
# A GPU frame over TdrDelay seconds (Windows default 2) makes Windows reset the card: device removed 0x887A0005.
$tdr = (Get-ItemProperty 'HKLM:\SYSTEM\CurrentControlSet\Control\GraphicsDrivers' -ErrorAction SilentlyContinue).TdrDelay
if (-not $tdr -or $tdr -lt 10) { Write-Warning 'TdrDelay sin subir: un frame largo de la GPU puede cerrar el juego (0x887A0005). Ver Set-GpuTimeout en el chat.' }

$env:VICTORY_GAME_DIR = $GameDir
# Warnings plus the per-second frame-rate line (INFO in victory_gpu::host).
if (-not $env:VICTORY_LOG) { $env:VICTORY_LOG = 'warn,victory_gpu::host=info,victory_loader::console_insn=info' }
# Laptop profile, over the launcher's own defaults (each still overridable with -More).
# 0.4 of 1080p = 768x432 3D scene: less GPU time per frame and smaller render targets (1.36 GB at 0.5).
# Measured: 1/3 (run 7, 22:02) gave the same 11-12 fps and 94-100% busy card as 0.4 (run 6) in the same
# cell, so the GPU time is not pixels: 0.4 stays.
# 2026-11-29: run 014449 (sticky windows) cut CPU prep to 83 ms and the card became a limit (67 ms/frame,
# VRAM 4.67/5.15 GB, targets 1.13 GB, so windows in card memory stop at the 90% bar). Back to 0.4 (768x432,
# UI still 1080p, own upscaler + CAS sharpen) in rendimiento; calidad keeps 0.5.
if (-not $env:VICTORY_RENDER_SCALE) { $env:VICTORY_RENDER_SCALE = $(if ($Mode -eq 'calidad') { '0.5' } else { '0.4' }) }
# 6 GB card (5.15 GB budget): run 3 had 4.78 GB on the card and 6.8 GB spilled to shared memory with the
# launcher's 94% texture room, so frames stalled on PCIe reads. Keep textures to 75% and reserve what the
# render targets measured (~1.07 GB) plus headroom.
$laptop = @{
    # Run 5 (21:40): with 800 MB of buffers on the card, 75% + 1400 MB kept for targets left the texture
    # queue "no room" at 3.7 of 5.15 GB used (3,040 textures waiting: untextured models). The targets
    # measure ~940 MB, so keep 1000 and let textures fill to 88%.
    # Run 6 (21:46) at 88% died like run 3: the card sat at 4.8 of 5.15 GB, shared memory climbed to
    # 7.1 of its 7.4 GB budget in a cutscene and the device was removed (no TDR). 80% keeps ~4.4 GB.
    # 72 since 2026-11-28 (was 80): leaves 72-90% of the card's budget to the windows in card memory below.
    VICTORY_TEXTURE_ROOM_PERCENT     = '72'
    VICTORY_CARD_ROOM_FOR_TARGETS_MB = '1000'
    VICTORY_TEXTURE_STAGE_MB         = '64'
    # Run 4 (21:32): the card held only 3.65 of its 5.15 GB while 4.6 GB sat in shared (PC) memory and the
    # GPU was 99% busy, i.e. waiting on PCIe reads. 768 MB of title buffers on the card took the cell from
    # ~6 to ~11 fps (run 6). Run 7: still 4.5 GB shared and the card busy regardless of resolution, with
    # buffers capped at 791 MB: 1280 MB. The 80% room above counts them, so textures make way.
    VICTORY_CARD_BUFFERS_MB          = '1280'
    # Lighting (2026-11-29): the user's interiors stayed dark and reddish with the laptop values below
    # (-LuzVieja). Default now = upstream v5.1/v5.2 lighting from Play-4GB-VRAM.cmd (AMBIENT 1.0, FLOOR 0.05,
    # ONCE 1, SHADE 0.5,0.5, AIR 2.0, MOST 3, SPECULAR 1.0, SHADOW_LIFT 0.8), plus NEUTRAL 0.6 (estimate
    # pulled toward grey: less red/orange cast on walls).
    VICTORY_AMBIENT_NEUTRAL          = '0.6'
    # Run 014449: haze in the shower and rooms again with upstream's AIR 2.0; 0.35 is what removed the veil in
    # runs 7-8 (restaurant, Nine months ago). Back: -More @{VICTORY_AMBIENT_AIR='2.0'}
    VICTORY_AMBIENT_AIR              = '0.35'
    # Upstream 99099e9 changed these three defaults in Play-4GB-VRAM.cmd (and 1d3507c had reverted them
    # "to restore full scene rendering"). Pinned to what every laptop run so far was measured with.
    VICTORY_CARD_AWAKE               = '1'
    VICTORY_PORT_CONSTANTS_ORDER_ALONE = '1'
    VICTORY_BVH_COPY                 = '1'
    # Run 012413 (05:38) died again at 6.7 of 7.4 GB shared with held uploads at 0 MB and zero fills at
    # 67 MB in all: the swings (5.7 -> 6.9 GB in 15 s) are the title-memory windows and other short-lived
    # copies. Upstream's 8 GB RAM profile values: windows let go sooner, fewer spare and dynamic slots.
    VICTORY_WINDOW_IDLE_MS           = '1500'
    # Run 20261128-105352 (camera cuts / world loads): device removed at 6.9 GB shared, of which the
    # title-memory windows alone held 5.4 GB (3,240 windows) while the squeeze ran 140 times: they were in
    # use, not idle. Windows are cut on a 1 MiB grid, and root views keep whole 4 MiB cells, although what is
    # read lies in about half of that (shadow.rs, window()/tails()). A 256 KiB grid and tails for root views
    # make each window nearer to what is read. Back: -More @{VICTORY_WINDOW_KB='1024'; VICTORY_WINDOW_TAILS='0'}
    # Run 20261128-234635: 285 GB of windows made and 288 GB let go in one session (the same memory copied
    # again and again). A window made again within 10 s of being let go now waits 4x as long when idle
    # (shadow.rs came_back; the squeeze past the shared guard is unchanged). Log: win_back_n / win_back_mb.
    # Back: -More @{VICTORY_WINDOW_STICKY='1'}
    VICTORY_WINDOW_STICKY            = '4'
    # Shaders are already cached (28k translations) and the driver library (host-pipelines.bin) is made during
    # loading, but run 021441 still built 100-600 pipelines in its first minutes in the world (1.6-5 fps).
    # The pipeline book lists them so Precargar-Shaders.cmd (victory warm --used) can make them before a run.
    VICTORY_PIPELINE_BOOK            = '1'
    # Profile 20261129-031123: RAM "pressure" (on at 3 GB free, off at 5) stays on all session here, and each
    # sweep threw away the 32 MB of spare list scratch, so lists made new upload buffers all the time (~5% of
    # the submitting thread). Now they go only in a real emergency. Back: -More @{VICTORY_SPARE_TRIM_CRITICAL='0'}
    VICTORY_SPARE_TRIM_CRITICAL      = '1'
    # VIctory-NVIDIA's: the helpers are woken as each submission begins (ported 2026-11-29). Balcony, same
    # spot, 3 min each: with it 106/125 ms per frame at 3-5k draws and worst second 202/264 ms; without
    # it 136 ms and worst 1017 ms. Back: -More 'VICTORY_PASSES_HOT=0'
    VICTORY_PASSES_HOT               = '1'
    # Six pass helpers instead of the default four (16 logical CPUs / 4). Balcony, same spot, 3 min each,
    # 4-6k draws: six 114 ms per frame, worst second 132 ms; four 119 ms, worst 260 ms (2026-11-29).
    # Back: -More 'VICTORY_WIDE_THREADS=4'
    VICTORY_WIDE_THREADS             = '6'
    VICTORY_WINDOW_KB                = '256'
    VICTORY_WINDOW_TAILS             = '1'
    # Resizable BAR is on here (nvidia-smi: BAR1 8192 MiB > 6 GB of VRAM): up to 1 GB of windows go to card
    # memory the CPU writes directly, with no copy in shared memory, while the card is under 90% of its budget.
    # Textures stop at 72% (above), so ~0.9 GB stays for the windows; the shared peak should drop by that much.
    # Off: -More @{VICTORY_WINDOWS_BAR_MB='0'; VICTORY_TEXTURE_ROOM_PERCENT='80'}
    VICTORY_WINDOWS_BAR_MB           = '1024'
    VICTORY_WINDOWS_BAR_PERCENT      = '90'
    VICTORY_SEND_SPARE_MB            = '16'
    VICTORY_DYNAMIC_SLOTS            = '262144'
    # Run 8 died at 7.1 GB shared although the guard (85%) throttled textures from 6.3 GB: guard earlier,
    # and from this build the guard also waits for the card at each present so its upload memory is freed.
    VICTORY_SHARED_GUARD_PERCENT     = '75'
    # Console native compute pipelines (device method 0x218): OFF. Run 9 (22:56) with them on drew a grey
    # screen (my 22:44 A/B measured fps only, not the picture). Stays off until checked against the image.
    VICTORY_NATIVE_COMPUTE           = '0'
    # Logs the layout of the two console pipeline methods the layer does not implement yet (few lines).
    VICTORY_PIPELINE_X_DUMP          = '1'
}
if ($Mode -eq 'calidad') {
    # Sharper textures and a 960x540 scene. Textures compete with the buffers above for VRAM.
    $laptop.VICTORY_TEXTURE_MAX_DIM = '1024'
    $laptop.VICTORY_TEXTURE_MAX_DIM_AUX = '512'
}
if ($LuzVieja) {
    # Laptop lighting of 2026-11-28 (runs 7-10): 0.35 air against haze, no single bounce, 1.4 ambient over a
    # 1.2 floor, shadow lift 1.0, lamp cap 4, title probe light at most 1.5x the estimate.
    $laptop.VICTORY_AMBIENT_ONCE = '0'; $laptop.VICTORY_SHADOW_LIFT = '1.0'
    $laptop.VICTORY_AMBIENT = '1.4'; $laptop.VICTORY_AMBIENT_FLOOR = '1.2'; $laptop.VICTORY_AMBIENT_LAMP = '4'; $laptop.VICTORY_AMBIENT_MOST = '1.5'
}
# Default since my own A/B on 2026-11-29 (balcony at start, same spot): old picture 10 fps GPU 96 ms, hazy with blue
# patches; NVIDIA picture with the 48 skips 9 fps GPU 82 ms, clean; with only NVIDIA's 2 skips 6-7 fps GPU 148 ms.
$ComoNvidia = -not $LuzAnterior
if ($ComoNvidia) {
    # VIctory-NVIDIA's play.rs: AMBIENT 0.8, AMBIENT_AIR 1, BVH_MISS 1, NAN_SCRUB 1, AMBIENT_SPECULAR off; every other
    # ambient knob at the code's own default (ONCE 0, FLOOR 0, SHADE 1,0.6, MOST 4, NEUTRAL 0, LAMP 20), no composer
    # shadow lift and no CAS (the title sharpens on its own). NAN_SCRUB is part of the shader cache key: the first
    # start translates the shaders again (slow load once; Precargar-Shaders.cmd nvidia warms that set).
    $laptop.VICTORY_AMBIENT = '0.8'; $laptop.VICTORY_AMBIENT_AIR = '1'; $laptop.VICTORY_AMBIENT_SPECULAR = '0'
    $laptop.VICTORY_AMBIENT_ONCE = '0'; $laptop.VICTORY_AMBIENT_FLOOR = '0'; $laptop.VICTORY_AMBIENT_SHADE = '1.0,0.6'
    $laptop.VICTORY_AMBIENT_MOST = '4'; $laptop.VICTORY_AMBIENT_NEUTRAL = '0'; $laptop.VICTORY_AMBIENT_LAMP = '20'
    $laptop.VICTORY_SHADOW_LIFT = '0'; $laptop.VICTORY_SHARPEN = '0'; $laptop.VICTORY_NAN_SCRUB = '1'; $laptop.VICTORY_BVH_MISS = '1'
    # VIctory-NVIDIA leaves out only these two (face relocation, heat haze); Play-4GB-VRAM.cmd skips 46 more (the ray
    # traced light, probes, skinning): what they would have written is never written, a suspect of the white snow that
    # stayed with SPECULAR 0 / lift 0 / CAS 0 (run 052837). Costs card time.
    if ($EfectosCompletos) { $laptop.VICTORY_SKIP_PIPELINES = '02384a60fda6f2d0,731a39171b568298' }
}
# Motion blur is the game's own option (save data settings.xml, title 7952987A), not a layer switch.
$gameSettings = Join-Path $env:LOCALAPPDATA 'VIctory\data\7952987A\storage\settings\settings.xml'
if (-not $Mostrar -and (Test-Path $gameSettings)) {
    $want = $(if ($MotionBlur) { 'true' } else { 'false' })
    $xml = [IO.File]::ReadAllText($gameSettings)
    $new = $xml -replace '<motionBlur value="(true|false)" />', "<motionBlur value=`"$want`" />"
    # Every start writes these explicitly, so going back to normal restores the game's values.
    $far = @{ normal = @('1.000000', '0.800000', '1.000000'); media = @('0.750000', '0.500000', '1.500000'); corta = @('0.500000', '0.250000', '2.500000') }[$Lejania]
    $new = $new -replace '<lodScale value="[-0-9.]+" />', "<lodScale value=`"$($far[0])`" />"
    $new = $new -replace '<grassLod value="[-0-9.]+" />', "<grassLod value=`"$($far[1])`" />"
    $new = $new -replace '<smallCullThreshold value="[-0-9.]+" />', "<smallCullThreshold value=`"$($far[2])`" />"
    $bias = $(if ($SinNieve) { '0.000000' } else { '-1.500000' })
    $new = $new -replace '<manualMipBias value="[-0-9.]+" />', "<manualMipBias value=`"$bias`" />"
    if ($new -ne $xml) { [IO.File]::WriteAllText($gameSettings, $new, [Text.UTF8Encoding]::new($false)) }
    Write-Host "Juego: motion blur $want, lejania $Lejania (lodScale $($far[0]), grassLod $($far[1]), smallCull $($far[2])), mipBias $bias" -ForegroundColor Cyan
}
foreach ($k in $laptop.Keys) { if (-not (Test-Path "Env:$k")) { Set-Item "Env:$k" $laptop[$k] } }
foreach ($k in $More.Keys) { Set-Item "Env:$k" $More[$k] }
if ($Mostrar) {
    Write-Host "Modo $Mode, escena $env:VICTORY_RENDER_SCALE, lejania $Lejania, sin nieve $([bool]$SinNieve), como nvidia $([bool]$ComoNvidia), juego: $GameDir" -ForegroundColor Cyan
    Get-ChildItem Env:VICTORY_* | Sort-Object Name | ForEach-Object { "  $($_.Name)=$($_.Value)" }
    exit 0
}

# Preload, as VIctory-NVIDIA's play.rs (warmup_mark): the first start of this victory.exe (its bytes) and shader settings
# runs `victory shaders` + `victory warm --used --library` before the game, then the same window starts the game.
$runnerExe = $(if ($env:VICTORY_RUNNER) { $env:VICTORY_RUNNER } else { Join-Path $PSScriptRoot 'target\release\victory.exe' })
if (-not $env:VICTORY_CACHE_DIR) { $env:VICTORY_CACHE_DIR = Join-Path $env:LOCALAPPDATA 'VIctory\cache-pareto' }
$markDir = Join-Path $env:LOCALAPPDATA 'VIctory\warmed-laptop'
$markKey = (Get-FileHash $runnerExe -Algorithm SHA256).Hash.Substring(0, 16) + '-scrub' + $(if ($env:VICTORY_NAN_SCRUB -eq '1') { '1' } else { '0' }) + '-early' + $(if ($env:VICTORY_EARLY_DEPTH -eq '1') { '1' } else { '0' })
$mark = Join-Path $markDir $markKey
if (-not $SinPrecarga -and ($Precargar -or -not (Test-Path $mark))) {
    Write-Host 'Precarga (solo la primera vez con esta version y estos shaders): traduciendo shaders y armando pipelines. Luego arranca el juego solo.' -ForegroundColor Yellow
    $began = Get-Date
    & $runnerExe shaders $GameDir 2>&1 | ForEach-Object { $l = "$_"; if ($l -match 'shaders in the cache|translated|error') { Write-Host "  $l" } }
    & $runnerExe warm --used --library 2>&1 | ForEach-Object { $l = "$_"; if ($l -match 'known|of \d+|made in|library') { Write-Host "  $l" } }
    if ($LASTEXITCODE -eq 0) { New-Item -ItemType Directory -Force $markDir | Out-Null; Set-Content $mark (Get-Date -Format s) }
    Write-Host ("Precarga terminada en {0:N0} min." -f ((Get-Date) - $began).TotalMinutes) -ForegroundColor Yellow
}
# Pin this exe to the NVIDIA card (Windows graphics preference, per user, per path).
$exe = Join-Path $PSScriptRoot 'target\release\victory.exe'
$pref = 'HKCU:\Software\Microsoft\DirectX\UserGpuPreferences'
if (-not (Test-Path $pref)) { New-Item $pref -Force | Out-Null }
if ((Get-ItemProperty $pref -ErrorAction SilentlyContinue).$exe -ne 'GpuPreference=2;') { Set-ItemProperty $pref -Name $exe -Value 'GpuPreference=2;' }

New-Item -ItemType Directory -Force logs | Out-Null
$log = Join-Path $PSScriptRoot ('logs\run-{0:yyyyMMdd-HHmmss}.log' -f (Get-Date))
$writer = [IO.StreamWriter]::new($log, $false, [Text.UTF8Encoding]::new($false)); $writer.AutoFlush = $true
if ($Perfil) {
    # A window set beforehand ('start,end,ms', seconds) is kept; the file always goes next to the log.
    $window = $(if ($env:VICTORY_PROFILE -match '^\d+,\d+,\d+$') { $env:VICTORY_PROFILE } else { '300,900,20' })
    $env:VICTORY_PROFILE = $window + ',' + ($log -replace '\\run-(\d+-\d+)\.log$', '\profile-$1.txt')
    Write-Host "Perfil ($window) -> $env:VICTORY_PROFILE" -ForegroundColor Cyan
    # The sampler is only in builds with the diagnostics feature (run 023812 with the normal build wrote nothing):
    #   cargo build --release -p victory --features diagnostics --target-dir target-diag
    $diag = Join-Path $PSScriptRoot 'target-diag\release\victory.exe'
    if (Test-Path $diag) { $env:VICTORY_RUNNER = $diag } else { Write-Warning "Falta $diag (compilar con --features diagnostics): el perfil no se va a escribir." }
}
$writer.WriteLine("# mode: $Mode, como nvidia: $([bool]$ComoNvidia), lejania: $Lejania" + $(if ($Perfil) { " profile: $env:VICTORY_PROFILE" } else { '' }))
$writer.WriteLine('# extra: ' +(($More.GetEnumerator() | ForEach-Object { "$($_.Name)=$($_.Value)" }) -join ' '))
Write-Host "Log: $log" -ForegroundColor Cyan
$ErrorActionPreference = 'Continue'
try {
    # stdin from nul: the upstream launcher pauses after a non-zero exit, a prompt this filtered output hides.
    & cmd.exe /c "`"$PSScriptRoot\Play-4GB-VRAM.cmd`" < nul" 2>&1 | ForEach-Object {
        $line = "$_"; $writer.WriteLine($line)
        if ($line -match 'WARN|ERROR|fps,|panic|exception') { Write-Host $line }
    }
} finally { $writer.Dispose() }
