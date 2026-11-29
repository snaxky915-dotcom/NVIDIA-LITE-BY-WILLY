//! Pipeline states. Both descriptions start as on PC: the root signature,
//! then the shader stages (five for graphics, one for compute); streams
//! carry the rest of the graphics state as subobjects of the standard
//! types.
//!
//! Host pipelines are made on a pipeline's first draw, not at creation:
//! The title creates some 60,000 pipelines in its first 20
//! seconds and draws with a few dozen (decision 0007, step 3). Shader
//! containers are shared by content hash and translated once, on first
//! use (decision 0003).
//!
//! shortcut: only vertex plus pixel pipelines from streams and compute
//! pipelines get host pipelines; mesh, tessellation and geometry stages,
//! and the plain graphics description, keep their containers only. The 32-byte
//! packet after the header stays zero: titles only copy it inline, which
//! our null command-list limits keep from running.
#![allow(clippy::not_unsafe_ptr_arg_deref)]

use std::collections::HashMap;
use std::mem::offset_of;
use std::sync::{Arc, Mutex, OnceLock};

use crate::object::{self, E_INVALIDARG, HRESULT, Iid, Object, PIPELINE, Table, This, guid};
use crate::resource::PAGEABLE_IIDS;

const PIPELINE_IIDS: [Iid; 4] = [
    guid(
        0x765a30f3,
        0xf624,
        0x4c6f,
        [0xa8, 0x28, 0xac, 0xe9, 0x48, 0x62, 0x24, 0x45],
    ),
    PAGEABLE_IIDS[0],
    PAGEABLE_IIDS[1],
    PAGEABLE_IIDS[2],
];

#[repr(C)]
pub(crate) struct Bytecode {
    code: *const u8,
    size: usize,
}

#[repr(C)]
pub(crate) struct GraphicsHead {
    root: This,
    /// Vertex, pixel, domain, hull, geometry.
    stages: [Bytecode; 5],
}

#[repr(C)]
pub(crate) struct ComputeHead {
    root: This,
    stage: Bytecode,
}

/// A shader container a title passed, shared by every pipeline with the
/// same bytes.
pub(crate) struct Shader {
    pub(crate) stage: &'static str,
    /// The first 8 bytes of its BLAKE3, as logged.
    pub(crate) hash: String,
    container: Vec<u8>,
    /// Its part in the stand-in for the indirect light.
    #[cfg(windows)]
    pub(crate) ambient: Option<crate::ambient::Role>,
    #[cfg(windows)]
    translated: OnceLock<Option<Translated>>,
    /// First sweep at which only the shader cache owned this container.
    #[cfg(windows)]
    idle_since: std::sync::atomic::AtomicU64,
}

impl std::fmt::Debug for Shader {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{} {}", self.stage, self.hash)
    }
}

/// Every container seen, by full content hash.
static SHADERS: std::sync::RwLock<Option<HashMap<[u8; 32], Arc<Shader>>>> = std::sync::RwLock::new(None);

/// For the memory lines: containers kept and their bytes, translations
/// kept and the bytes of their host code.
static KEPT: [std::sync::atomic::AtomicU64; 4] = [const { std::sync::atomic::AtomicU64::new(0) }; 4];

/// What the shader table and the pipeline library keep in memory:
/// containers and their bytes, translations and their bytes, the bytes of
/// the library's file (kept whole while the library lives) and what its
/// last save wrote.
#[cfg(windows)]
#[cfg_attr(not(feature = "diagnostics"), allow(dead_code))]
pub(crate) fn kept() -> [u64; 7] {
    use std::sync::atomic::Ordering::Relaxed;
    [
        KEPT[0].load(Relaxed),
        KEPT[1].load(Relaxed),
        KEPT[2].load(Relaxed),
        KEPT[3].load(Relaxed),
        library::BLOB.load(Relaxed),
        library::SAVED.load(Relaxed),
        library::TRIMMED_BYTES.load(Relaxed),
    ]
}

/// The shared container for `bytes`.
fn shader(stage: &'static str, bytes: &[u8]) -> Arc<Shader> {
    let full = blake3::hash(bytes);
    {
        let shaders = SHADERS.read().unwrap_or_else(|e| e.into_inner());
        if let Some(shader) = shaders.as_ref().and_then(|map| map.get(full.as_bytes())) {
            #[cfg(windows)]
            shader.idle_since.store(0, std::sync::atomic::Ordering::Relaxed);
            return shader.clone();
        }
    }
    let mut shaders = SHADERS.write().unwrap_or_else(|e| e.into_inner());
    let shader = shaders
        .get_or_insert_with(HashMap::new)
        .entry(*full.as_bytes())
        .or_insert_with(|| {
            KEPT[0].fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            KEPT[1].fetch_add(bytes.len() as u64, std::sync::atomic::Ordering::Relaxed);
            Arc::new(Shader {
                stage,
                hash: full.to_hex()[..16].to_owned(),
                container: bytes.to_vec(),
                #[cfg(windows)]
                ambient: (stage == "compute").then(|| crate::ambient::role(bytes)).flatten(),
                #[cfg(windows)]
                translated: OnceLock::new(),
                #[cfg(windows)]
                idle_since: std::sync::atomic::AtomicU64::new(0),
            })
        })
        .clone();
    #[cfg(windows)]
    shader.idle_since.store(0, std::sync::atomic::Ordering::Relaxed);
    shader
}

/// Only evict shaders owned solely by the cache, after an idle grace period.
/// A pending compile, host pipeline or title pipeline keeps its own Arc.
#[cfg(windows)]
fn trim_shaders() {
    use std::sync::atomic::Ordering::Relaxed;
    static ON: OnceLock<bool> = OnceLock::new();
    if !*ON.get_or_init(|| std::env::var_os("VICTORY_SHADER_TRIM").is_some_and(|v| v == "1")) {
        return;
    }
    let now = crate::host::now_ms().saturating_add(1);
    let grace = if crate::residency::pressured() { 5_000 } else { 30_000 };
    let mut gone = Vec::new();
    {
        let Ok(mut shaders) = SHADERS.try_write() else { return };
        let Some(map) = shaders.as_mut() else { return };
        let keys: Vec<_> = map
            .iter()
            .filter_map(|(key, shader)| {
                let before = shader.idle_since.load(Relaxed);
                let (since, evict) = shader_idle(Arc::strong_count(shader), before, now, grace);
                shader.idle_since.store(since, Relaxed);
                evict.then_some(*key)
            })
            .collect();
        for key in keys {
            if let Some(shader) = map.remove(&key) {
                KEPT[0].fetch_sub(1, Relaxed);
                KEPT[1].fetch_sub(shader.container.len() as u64, Relaxed);
                if let Some(Some(t)) = shader.translated.get() {
                    KEPT[2].fetch_sub(1, Relaxed);
                    KEPT[3].fetch_sub(t.dxil.len() as u64, Relaxed);
                }
                gone.push(shader);
            }
        }
        if map.capacity() > map.len().saturating_mul(4).max(1024) {
            map.shrink_to_fit();
        }
    }
    if !gone.is_empty() {
        tracing::info!(count = gone.len(), "released idle shader containers and translations");
    }
    drop(gone);
}

#[cfg(windows)]
fn shader_idle(owners: usize, since: u64, now: u64, grace: u64) -> (u64, bool) {
    if owners != 1 {
        (0, false)
    } else if since == 0 {
        (now, false)
    } else {
        (since, now.saturating_sub(since) >= grace)
    }
}

/// A translated shader and the console resources its code reads.
#[cfg(windows)]
pub(crate) struct Translated {
    pub(crate) host: victory_shader::emit::HostShader,
    /// Bytecode stored separately so it can be dropped after PSO creation
    /// (`VICTORY_DROP_DXIL=1`) and reloaded from disk cache on demand.
    dxil: DxilBytes,
    /// A compute program's threads in a group.
    pub(crate) threads: Option<[u32; 3]>,
    pub(crate) used: Vec<victory_shader::UsedResource>,
    pub(crate) tables: crate::draw::TablePlan,
    /// Whether the shader's code can store to buffer memory ([`stores`]);
    /// true when its code is not known.
    pub(crate) stores: bool,
    /// Whether it can store through raw addresses ([`stores_by_address`]).
    pub(crate) stores_by_address: bool,
    /// Whether it stores through a view it picks from the heap by an index,
    /// once asked (`crate::picked`).
    pub(crate) picks: std::sync::atomic::AtomicU8,
}

// Neptune / RodriON VI b51451f (GPL-3.0). Keep bytecode leases alive
// across concurrent PSO builds, even when the retained copy is released.
#[cfg(windows)]
struct DxilBytes(Mutex<Option<Arc<Vec<u8>>>>);

#[cfg(windows)]
impl DxilBytes {
    fn new(bytes: Vec<u8>) -> Self {
        Self(Mutex::new(Some(Arc::new(bytes))))
    }
    fn len(&self) -> usize {
        self.0.lock().unwrap_or_else(|e| e.into_inner()).as_ref().map_or(0, |d| d.len())
    }
    fn lease(&self, load: impl FnOnce() -> Option<Vec<u8>>, added: impl FnOnce(usize)) -> Option<Arc<Vec<u8>>> {
        let mut held = self.0.lock().unwrap_or_else(|e| e.into_inner());
        if held.is_none() {
            let bytes = load()?;
            added(bytes.len());
            *held = Some(Arc::new(bytes));
        }
        held.clone()
    }
    fn release(&self, removed: impl FnOnce(usize)) {
        let mut held = self.0.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(bytes) = held.take() {
            removed(bytes.len());
        }
    }
}

#[cfg(windows)]
fn drop_dxil() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| std::env::var_os("VICTORY_DROP_DXIL").is_some_and(|v| v == "1"))
}

#[cfg(windows)]
impl Shader {
    pub(crate) fn dxil(&self) -> Option<Arc<Vec<u8>>> {
        self.translated()?.dxil.lease(
            || {
                crate::shader_cache::host_shader(&self.container)
                    .map(|s| s.dxil)
                    .map_err(|e| tracing::warn!(hash = %self.hash, error = %e, "could not reload translated DXIL"))
                    .ok()
            },
            |len| {
                KEPT[3].fetch_add(len as u64, std::sync::atomic::Ordering::Relaxed);
            },
        )
    }

    pub(crate) fn release_dxil(&self) {
        if drop_dxil()
            && let Some(Some(t)) = self.translated.get()
        {
            t.dxil.release(|len| {
                KEPT[3].fetch_sub(len as u64, std::sync::atomic::Ordering::Relaxed);
            });
        }
    }

    /// The translation, made on first use; a shader that does not
    /// translate is logged once.
    pub(crate) fn translated(&self) -> Option<&Translated> {
        self.translated
            .get_or_init(|| {
                let done = translate(&self.container);
                // `VICTORY_SHADER_SAVE=<dir>`: each shader as the title gave it (`.cdxil`) and as
                // translated (`.dxil`), by the hash crash reports name it with
                if let Some(dir) = std::env::var_os("VICTORY_SHADER_SAVE") {
                    let dir = std::path::PathBuf::from(dir);
                    let _ = std::fs::create_dir_all(&dir);
                    let stem = format!("{}.{}", self.hash, self.stage);
                    let _ = std::fs::write(dir.join(format!("{stem}.cdxil")), &self.container);
                    if let Ok(t) = &done
                        && let Some(bytes) = t.dxil.lease(|| None, |_| {})
                    {
                        let _ = std::fs::write(dir.join(format!("{stem}.dxil")), &*bytes);
                    }
                }
                if let Ok(t) = &done {
                    KEPT[2].fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                    KEPT[3].fetch_add(t.dxil.len() as u64, std::sync::atomic::Ordering::Relaxed);
                }
                match &done {
                    Ok(t) => tracing::info!(
                        stage = self.stage,
                        hash = %self.hash,
                        user_data = t.host.user_data.len(),
                        samplers = t.host.samplers.len(),
                        "shader translated"
                    ),
                    Err(e) => tracing::warn!(
                        stage = self.stage,
                        hash = %self.hash,
                        error = %e,
                        "shader does not translate; its pipelines' draws are dropped"
                    ),
                }
                done.ok()
            })
            .as_ref()
    }
}

#[cfg(windows)]
impl Shader {
    /// The console programs of the container; `None` if they are not known.
    pub(crate) fn programs(&self) -> Option<Vec<victory_shader::NativeProgram>> {
        use victory_shader::{Container, FourCC};
        let c = Container::parse(&self.container).ok()?;
        let part = c.part(FourCC::DXIL).or(c.part(FourCC::ACCC))?;
        victory_shader::native_programs(part.data).ok()
    }
}

#[cfg(windows)]
fn translate(container: &[u8]) -> Result<Translated, String> {
    use victory_shader::{Container, FourCC, HwStage};
    // The translation depends on it (a view index past a capped heap).
    crate::descriptor::host::probe_view_limit();
    let c = Container::parse(container).map_err(|e| e.to_string())?;
    let programs = match c.part(FourCC::DXIL).or(c.part(FourCC::ACCC)) {
        Some(part) => victory_shader::native_programs(part.data).map_err(|e| e.to_string())?,
        None => Vec::new(),
    };
    let mut host = crate::shader_cache::host_shader(container)?;
    let dxil = DxilBytes::new(std::mem::take(&mut host.dxil));
    let stores = programs.is_empty() || programs.iter().any(stores);
    let threads = programs.iter().find_map(|p| match &p.io {
        victory_shader::native::StageIo::Cs(cs) if cs.threads.iter().all(|&n| n > 0) => Some(cs.threads),
        _ => None,
    });
    let stores_by_address = programs.is_empty() || programs.iter().any(stores_by_address);
    let used = programs
        .into_iter()
        .find(|p| {
            matches!(
                p.stage,
                HwStage::Vs | HwStage::Ps | HwStage::Ms | HwStage::Cs
            )
        })
        .map(|p| p.used)
        .unwrap_or_default();
    let tables = crate::draw::TablePlan::new(&used, &host.root_indexed_views);
    Ok(Translated {
        host,
        dxil,
        threads,
        used,
        tables,
        stores,
        stores_by_address,
        picks: Default::default(),
    })
}

/// The compute pipelines of the console's ray-tracing structure builder
/// (`XboxBvhBuilder.dll`; its programs are the ones with a spilled
/// user-data table) run **all or none**. Its stages feed each other
/// through memory: a stage that runs on what a dropped stage never wrote
/// computes its store offsets from garbage. The structures lie in plain
/// title memory, between the title's own objects, and a root view has no
/// size, so those stores land on the neighbours (run 98, with 14 of 35
/// stages translated: the title died within a second of the first builder
/// submission, on pointers that had become bounding-box bit patterns).
///
/// So a builder dispatch runs only while every builder pipeline the title
/// has created has a host pipeline; the first builder dispatch makes them
/// all on the spot instead of over the next frames (a stage "still being
/// made" would be a dropped stage). While one cannot be made the builder
/// is off; it is looked at again when the title creates another. A stage
/// that could not be bound stops the stages after it for the rest of that
/// frame and the next ([`builder_rests`]); it turned the builder off for the
/// rest of the run at first.
///
/// shortcut: and only with `VICTORY_BVH_BUILDER=1`, until a run has shown
/// the whole builder and the host side of title memory by address
/// (`memory.rs`) working on a card; nothing reads the structures before
/// the programs that walk them translate.
#[cfg(windows)]
struct Builder {
    pipelines: Vec<Arc<make::Pending>>,
    /// Every one of `pipelines` has a host pipeline.
    whole: bool,
    /// One could not be made, of so many (0: none).
    off: usize,
    /// No stage runs before this frame.
    rests: u64,
}

#[cfg(windows)]
static BUILDER: Mutex<Builder> = Mutex::new(Builder {
    pipelines: Vec::new(),
    whole: false,
    off: 0,
    rests: 0,
});

/// Whether `shaders` are a pipeline of the structure builder.
#[cfg(windows)]
fn of_builder(shaders: &[Arc<Shader>]) -> bool {
    use victory_shader::{Container, FourCC};
    let [shader] = shaders else { return false };
    if shader.stage != "compute" {
        return false;
    }
    let Ok(c) = Container::parse(&shader.container) else {
        return false;
    };
    c.part(FourCC::DXIL)
        .and_then(|part| victory_shader::native_programs(part.data).ok())
        .is_some_and(|programs| programs.iter().any(victory_shader::spill::is_spilled))
}

/// `VICTORY_BVH_QUARANTINE=1`: what the structure builder's stages store
/// stays in the host's copies and is not copied back into title memory. A
/// check for a first run of the whole builder: a stage that stores where
/// it should not can then not reach the title's own objects (run 98), and
/// the programs that walk the structures read the host's copies anyway.
/// shortcut: not a way to run: the title also reads results back (sizes,
/// counters) and gets none, and a copy's pages are overwritten from title
/// memory when the title writes them.
#[cfg(windows)]
pub(crate) fn builder_quarantined(this: This) -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    is_builder(this) && *ON.get_or_init(|| std::env::var_os("VICTORY_BVH_QUARANTINE").is_some_and(|v| v == "1"))
}

/// Whether the title's pipeline `this` is one of the structure builder's.
#[cfg(windows)]
pub(crate) fn is_builder(this: This) -> bool {
    !this.is_null() && pipeline(this).builder
}

/// A stage of the builder was dropped after all: none runs for the rest of
/// this frame and the next (what it fed is not there).
#[cfg(windows)]
pub(crate) fn builder_rests(why: &'static str) {
    let mut b = BUILDER.lock().unwrap_or_else(|e| e.into_inner());
    b.rests = crate::frame::current() + 2;
    static SAID: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    if SAID.fetch_add(1, std::sync::atomic::Ordering::Relaxed) < 20 {
        tracing::warn!(why, "the ray-tracing structure builder rests for this frame and the next: its stages run all or none");
    }
}

/// At a dispatch of a builder pipeline: whether the builder runs (see
/// [`Builder`]).
#[cfg(windows)]
pub(crate) fn builder_runs() -> bool {
    static ALLOWED: OnceLock<bool> = OnceLock::new();
    if !*ALLOWED.get_or_init(|| std::env::var_os("VICTORY_BVH_BUILDER").is_some_and(|v| v == "1")) {
        return false;
    }
    let mut b = BUILDER.lock().unwrap_or_else(|e| e.into_inner());
    if b.off == b.pipelines.len() || crate::frame::current() < b.rests {
        return false;
    }
    if b.whole {
        return true;
    }
    let missing: Vec<String> = b.pipelines.iter().filter(|p| !make::now(p)).map(|p| make::hashes(p)).collect();
    if !missing.is_empty() {
        b.off = b.pipelines.len();
        tracing::warn!(
            missing = missing.len(),
            of = b.pipelines.len(),
            which = ?missing,
            "the ray-tracing structure builder stays off: not all of its programs have a host pipeline, and its stages run all or none"
        );
        return false;
    }
    b.off = 0;
    tracing::info!(
        pipelines = b.pipelines.len(),
        "the ray-tracing structure builder runs: all of its programs have host pipelines"
    );
    b.whole = true;
    true
}

/// Whether a console program can store to buffer memory: it has a buffer,
/// typed-buffer, scalar-memory, flat or global store or atomic, or code
/// that is not all known (an instruction of those kinds outside our table,
/// an indirect jump, code that does not decode). Stores to textures
/// (image instructions) and to the program's own scratch memory do not
/// count: neither reaches a buffer's host copy. After upstream #413,
/// which leaves scalar-memory stores out and counts image stores.
#[cfg(windows)]
fn stores(program: &victory_shader::NativeProgram) -> bool {
    use victory_shader::gfx10::{Encoding, decode};
    let Ok(code) = decode(&program.code) else {
        return true;
    };
    code.iter().any(|i| {
        let name = i.name();
        match i.encoding {
            Encoding::Mubuf
            | Encoding::Mtbuf
            | Encoding::Smem
            | Encoding::Flat
            | Encoding::Global => name.is_none_or(|n| {
                (n.contains("store") || n.contains("atomic")) && !n.contains("scratch")
            }),
            Encoding::Sop1 => name.is_none_or(|n| matches!(n, "s_setpc_b64" | "s_swappc_b64")),
            _ => false,
        }
    })
}

/// Whether a console program can store to memory through raw addresses
/// (`crate::memory`): a flat or global store or atomic, or code that does
/// not decode. The programs that only walk ray-tracing structures do not,
/// whatever they store through views.
#[cfg(windows)]
fn stores_by_address(program: &victory_shader::NativeProgram) -> bool {
    use victory_shader::gfx10::{Encoding, decode};
    let Ok(code) = decode(&program.code) else {
        return true;
    };
    code.iter().any(|i| {
        matches!(i.encoding, Encoding::Flat | Encoding::Global)
            && i.name()
                .is_none_or(|n| (n.contains("store") || n.contains("atomic")) && !n.contains("scratch"))
    })
}

#[repr(C)]
struct Pipeline {
    object: Object,
    packet: [u32; 8],
    /// Each used stage's container.
    shaders: Vec<Arc<Shader>>,
    /// Whether a list has bound it yet (its shaders are logged then).
    bound: std::sync::atomic::AtomicBool,
    /// What its host pipeline is made from, and the host pipeline once made
    /// (by a worker: the title may release the pipeline meanwhile).
    #[cfg(windows)]
    host: Arc<make::Pending>,
    /// One of the ray-tracing structure builder's ([`Builder`]).
    #[cfg(windows)]
    builder: bool,
}
const _: () = assert!(offset_of!(Pipeline, packet) == 0x10);

/// Stage names, in description order.
const GRAPHICS_STAGES: [&str; 5] = ["vertex", "pixel", "domain", "hull", "geometry"];

fn pipeline<'a>(this: This) -> &'a Pipeline {
    // SAFETY: the title passes one of our pipelines.
    unsafe { &*this.cast::<Pipeline>() }
}

/// List method: logs each pipeline's shaders the first time a list binds
/// it, so a run lists the shaders its frames need first.
pub(crate) fn bound(this: This) {
    if this.is_null() {
        return;
    }
    let p = pipeline(this);
    if p.bound.swap(true, std::sync::atomic::Ordering::Relaxed) {
        return;
    }
    let frame = crate::frame::current();
    for shader in &p.shaders {
        tracing::info!(pipeline = ?this, frame, stage = shader.stage, size = shader.container.len(), hash = %shader.hash, "first bind");
    }
}

/// The host pipeline of a title pipeline; `None` if one of its shaders does
/// not translate, the host refuses it, or it is still being made (its first
/// use starts that, see [`make`]).
#[cfg(windows)]
pub(crate) fn host_pipeline<'a>(this: This) -> Option<&'a host::HostPipeline> {
    if this.is_null() {
        return None;
    }
    make::ready(&pipeline(this).host)
}

/// Host pipelines queued and not made yet.
#[cfg(windows)]
pub(crate) fn making() -> u64 {
    make::waiting()
}

/// Draws and dispatches dropped since the last [`take_drops`], by reason
/// (diagnostics).
#[cfg(all(windows, feature = "diagnostics"))]
static DROPS: Mutex<Option<HashMap<String, u64>>> = Mutex::new(None);

/// Shader hashes as printed in the pipeline diagnostics.
#[cfg(windows)]
fn parse_skip_hashes(value: &str) -> std::collections::HashSet<String> {
    value
        .split(',')
        .map(str::trim)
        .filter(|hash| !hash.is_empty() && !hash.eq_ignore_ascii_case("none"))
        .filter_map(|hash| {
            if hash.len() == 16 && hash.bytes().all(|byte| byte.is_ascii_hexdigit()) {
                Some(hash.to_ascii_lowercase())
            } else {
                tracing::warn!(
                    hash,
                    "VICTORY_SKIP_PIPELINES expects 16-digit shader hashes"
                );
                None
            }
        })
        .collect()
}

#[cfg(windows)]
fn skipped_shader(p: &Pipeline) -> Option<&str> {
    static HASHES: OnceLock<std::collections::HashSet<String>> = OnceLock::new();
    let hashes = HASHES.get_or_init(|| {
        let value = std::env::var("VICTORY_SKIP_PIPELINES").unwrap_or_default();
        let parsed = parse_skip_hashes(&value);
        if !parsed.is_empty() {
            tracing::info!(count = parsed.len(), "VICTORY_SKIP_PIPELINES active");
        }
        parsed
    });
    if hashes.is_empty() {
        return None;
    }
    p.shaders
        .iter()
        .find(|shader| hashes.contains(&shader.hash))
        .map(|shader| shader.hash.as_str())
}

#[cfg(windows)]
pub(crate) fn is_skipped(this: This) -> bool {
    !this.is_null() && skipped_shader(pipeline(this)).is_some()
}

/// Counts a draw or dispatch of `this` intentionally skipped or dropped
/// for want of a host pipeline (diagnostics).
#[cfg(all(windows, feature = "diagnostics"))]
pub(crate) fn note_drop(this: This) {
    let why = if this.is_null() {
        Some("no pipeline set".to_owned())
    } else {
        let p = pipeline(this);
        skipped_shader(p)
            .map(|hash| format!("skipped shader {hash}"))
            .or_else(|| make::missing(&p.host))
    };
    if let Some(why) = why {
        note_why(why);
    }
}

/// Counts a draw or dispatch dropped for `why` (diagnostics).
#[cfg(all(windows, feature = "diagnostics"))]
pub(crate) fn note_why(why: String) {
    crate::capture::op(0, || format!("DROPPED {why}"));
    let mut drops = DROPS.lock().unwrap_or_else(|e| e.into_inner());
    *drops.get_or_insert_with(HashMap::new).entry(why).or_default() += 1;
}

/// The drops counted since the last call, most first (diagnostics).
#[cfg(all(windows, feature = "diagnostics"))]
pub(crate) fn take_drops() -> Vec<(String, u64)> {
    let drops = DROPS.lock().unwrap_or_else(|e| e.into_inner()).take();
    let mut drops: Vec<(String, u64)> = drops.into_iter().flatten().collect();
    // Frame reports only show the first 40 reasons. Keep ties ordered so
    // a HashMap iteration order change cannot change which reasons appear.
    drops.sort_unstable_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    drops
}

/// The stage's container, if it has one.
fn copy(stage: &'static str, code: &Bytecode) -> Option<Arc<Shader>> {
    if code.code.is_null() || code.size == 0 {
        return None;
    }
    // SAFETY: the title passes `size` bytes of shader code.
    Some(shader(stage, unsafe {
        std::slice::from_raw_parts(code.code, code.size)
    }))
}

fn hand_out(
    shaders: Vec<Arc<Shader>>,
    #[cfg(windows)] graphics: Option<Box<host::GraphicsState>>,
    iid: *const Iid,
    out: *mut This,
) -> HRESULT {
    tracing::trace!(?shaders, "pipeline state");
    #[cfg(windows)]
    let host = Arc::new(make::Pending::new(shaders.clone(), graphics));
    #[cfg(windows)]
    known::note(host.key(), &shaders, host.graphics.as_deref());
    #[cfg(windows)]
    make::early(&host);
    #[cfg(windows)]
    let builder = of_builder(&shaders);
    #[cfg(windows)]
    if builder {
        // Another stage: the group is looked at again at its next dispatch.
        let mut b = BUILDER.lock().unwrap_or_else(|e| e.into_inner());
        b.pipelines.push(host.clone());
        b.whole = false;
    }
    let pipeline = Box::new(Pipeline {
        object: Object::new(&FUNCTIONS),
        packet: [0; 8],
        #[cfg(windows)]
        host,
        #[cfg(windows)]
        builder,
        shaders,
        bound: std::sync::atomic::AtomicBool::new(false),
    });
    object::hand_out(PIPELINE, pipeline, iid, &PIPELINE_IIDS, out)
}

/// Device method.
pub(crate) extern "system" fn create_graphics(
    _: This,
    desc: *const GraphicsHead,
    iid: *const Iid,
    out: *mut This,
) -> HRESULT {
    // SAFETY: the title passes a description (null is tolerated).
    let Some(desc) = (unsafe { desc.as_ref() }) else {
        return E_INVALIDARG;
    };
    let stages = GRAPHICS_STAGES.iter().zip(&desc.stages);
    let shaders = stages.filter_map(|(s, c)| copy(s, c)).collect();
    hand_out(
        shaders,
        #[cfg(windows)]
        None,
        iid,
        out,
    )
}

/// Device method.
pub(crate) extern "system" fn create_compute(
    _: This,
    desc: *const ComputeHead,
    iid: *const Iid,
    out: *mut This,
) -> HRESULT {
    // SAFETY: the title passes a description (null is tolerated).
    let Some(desc) = (unsafe { desc.as_ref() }) else {
        return E_INVALIDARG;
    };
    hand_out(
        copy("compute", &desc.stage).into_iter().collect(),
        #[cfg(windows)]
        None,
        iid,
        out,
    )
}

/// Device method 0x1f0: the plain compute description plus console
/// extensions `(desc, extension count, extensions, iid, out)`.
/// shortcut: the extensions (console shader settings) are ignored, as is
/// the rest of the description.
pub(crate) extern "system" fn create_compute_x(
    this: This,
    desc: *const ComputeHead,
    _extensions: u32,
    _extended: *const u8,
    iid: *const Iid,
    out: *mut This,
) -> HRESULT {
    create_compute(this, desc, iid, out)
}

/// Device method 0x218: a compute pipeline from the console's own compiled
/// pieces, `(this, record, iid, out)`. The record (12 words, as logged with
/// `VICTORY_PIPELINE_X_DUMP=1`): the root signature, then (pointer, size)
/// of the pipeline registers (0x1c B), of the pipeline metadata (0x14 B), of
/// the GFX10 code and of the program metadata, then two pointers and a hash.
/// These are exactly the entries of an `FSPX` blob (kinds 0, 1, 6 and 7:
/// `victory_shader::native::fspx_program`), so they are put into one, in an
/// `ACCC` part of a container of our own, and go the way the AMD upscaler's
/// compute shaders already go. `VICTORY_NATIVE_COMPUTE=1` turns it on; off,
/// the title goes without these pipelines, as before.
pub(crate) extern "system" fn create_native_compute(
    this: This,
    record: *const u64,
    iid: *const Iid,
    out: *mut This,
) -> HRESULT {
    #[cfg(windows)]
    {
        static ON: OnceLock<bool> = OnceLock::new();
        if *ON.get_or_init(|| std::env::var_os("VICTORY_NATIVE_COMPUTE").is_some_and(|v| v == "1"))
            && let Some(container) = native_compute_container(record)
        {
            // Only a pipeline whose program translates: one that does not
            // would be handed out and then dropped at every dispatch, while
            // the title, told the creation failed, takes another way (run 9:
            // with ~300 such pipelines handed out the picture was all grey).
            let program = shader("compute", &container);
            // `VICTORY_NATIVE_COMPUTE_SHARD=<k>/<n>`: only the programs whose
            // hash is k modulo n, to find the ones that draw wrong by halves.
            static SHARD: OnceLock<Option<(u64, u64)>> = OnceLock::new();
            let shard = *SHARD.get_or_init(|| {
                let v = std::env::var("VICTORY_NATIVE_COMPUTE_SHARD").ok()?;
                let (k, n) = v.trim().split_once('/')?;
                let (k, n) = (k.parse::<u64>().ok()?, n.parse::<u64>().ok()?);
                (n > 0).then_some((k % n, n))
            });
            let outside = shard.is_some_and(|(k, n)| {
                u64::from_str_radix(&program.hash, 16).map_or(true, |h| h % n != k)
            });
            // `VICTORY_NATIVE_COMPUTE_DENY=<hash>,...`: these are refused as
            // before (the creation fails), to single out one that draws wrong.
            static DENY: OnceLock<std::collections::HashSet<String>> = OnceLock::new();
            let deny = DENY.get_or_init(|| {
                std::env::var("VICTORY_NATIVE_COMPUTE_DENY")
                    .map(|v| parse_skip_hashes(&v))
                    .unwrap_or_default()
            });
            if outside || deny.contains(&program.hash) || program.translated().is_none() {
                return crate::device::unknown_pipeline::<0x218>(this, record.cast(), iid, out);
            }
            tracing::info!(hash = %program.hash, "native compute made");
            static MADE: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
            let made = MADE.fetch_add(1, std::sync::atomic::Ordering::Relaxed) + 1;
            if made == 1 || made.is_power_of_two() {
                tracing::warn!(made, "console native compute pipelines made (VICTORY_NATIVE_COMPUTE)");
            }
            return hand_out(vec![program], None, iid, out);
        }
    }
    crate::device::unknown_pipeline::<0x218>(this, record.cast(), iid, out)
}

/// Device method 0x1c8: a graphics pipeline from the console's own compiled
/// programs, `(this, record, iid, out)`. The record (44 words, as saved with
/// `VICTORY_PIPELINE_X_SAVE`): the root signature; (pointer, size) of the
/// register packet; of the pipeline metadata (the vertex input layout); of
/// the pixel program's code and metadata; of the vertex program's code and
/// metadata; then the other stages (none seen) and the render state.
/// Each program goes into a container of its own
/// (`victory_shader::emit::x_container`): parameter i of the vertex program
/// feeds attribute i of the pixel program, as many as the packet says. The
/// render state is not read yet: the host's defaults (as for the plain
/// method). `VICTORY_NATIVE_GRAPHICS=1` turns it on; off, the title goes
/// without these pipelines, as before. Only a pair whose two programs
/// translate is handed out.
pub(crate) extern "system" fn create_native_graphics(
    this: This,
    record: *const u64,
    iid: *const Iid,
    out: *mut This,
) -> HRESULT {
    #[cfg(windows)]
    {
        static ON: OnceLock<bool> = OnceLock::new();
        if *ON.get_or_init(|| std::env::var_os("VICTORY_NATIVE_GRAPHICS").is_some_and(|v| v == "1"))
            && let Some(([vs, ps], packet, exported)) = native_graphics_containers(record)
        {
            let (vs, ps, packet) = (shader("vertex", &vs), shader("pixel", &ps), packet);
            // `VICTORY_NATIVE_GRAPHICS_DENY=<hash>,...` (vertex or pixel
            // program hashes): refused as before, to single out one that
            // draws wrong.
            static DENY: OnceLock<std::collections::HashSet<String>> = OnceLock::new();
            let deny = DENY.get_or_init(|| {
                std::env::var("VICTORY_NATIVE_GRAPHICS_DENY").map(|v| parse_skip_hashes(&v)).unwrap_or_default()
            });
            let denied = deny.contains(&vs.hash) || deny.contains(&ps.hash);
            if !denied && vs.translated().is_some() && ps.translated().is_some() {
                tracing::info!(vs = %vs.hash, ps = %ps.hash, "native graphics made");
                static MADE: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
                let made = MADE.fetch_add(1, std::sync::atomic::Ordering::Relaxed) + 1;
                if made == 1 || made.is_power_of_two() {
                    tracing::warn!(made, "console native graphics pipelines made (VICTORY_NATIVE_GRAPHICS)");
                }
                let shaders = vec![vs, ps];
                let hr = hand_out(shaders.clone(), None, iid, out);
                // SAFETY: on success `out` holds the object just handed out.
                if hr >= 0 && !out.is_null() && let Some(made) = unsafe { out.as_ref() } {
                    let mut state = host::GraphicsState::from_x_packet(&packet);
                    // Targets the pixel program does not export to are not
                    // written (a depth-only pass wrote black silhouettes).
                    state.keep_targets(exported);
                    X_GRAPHICS.lock().unwrap_or_else(|e| e.into_inner()).insert(
                        *made as usize,
                        XGraphics { shaders, state, variants: HashMap::new() },
                    );
                }
                return hr;
            }
        }
    }
    crate::device::unknown_pipeline::<0x1c8>(this, record.cast(), iid, out)
}

/// A console graphics pipeline's programs and render state, by its object:
/// its host pipelines are made at draws, one for each set of render target
/// and depth formats ([`x_host_pipeline`]).
#[cfg(windows)]
struct XGraphics {
    shaders: Vec<Arc<Shader>>,
    state: host::GraphicsState,
    variants: HashMap<(Vec<i32>, i32), Option<&'static host::HostPipeline>>,
}

#[cfg(windows)]
// SAFETY: D3D12 objects and plain data; the map is behind a lock.
unsafe impl Send for XGraphics {}

#[cfg(windows)]
static X_GRAPHICS: std::sync::LazyLock<Mutex<HashMap<usize, XGraphics>>> =
    std::sync::LazyLock::new(|| Mutex::new(HashMap::new()));

/// The host pipeline of a console graphics pipeline (device method 0x1c8)
/// for the draw's render target and depth formats, made on first use and
/// kept (for the run). `None` for another pipeline or if it cannot be made.
#[cfg(windows)]
pub(crate) fn x_host_pipeline(
    this: This,
    targets: &[windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT],
    depth: windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT,
) -> Option<&'static host::HostPipeline> {
    let mut map = X_GRAPHICS.lock().unwrap_or_else(|e| e.into_inner());
    let x = map.get_mut(&(this as usize))?;
    let key = (targets.iter().map(|f| f.0).collect::<Vec<_>>(), depth.0);
    if let Some(&made) = x.variants.get(&key) {
        return made;
    }
    let g = x.state.with_formats(targets, depth);
    let made = host::HostPipeline::new(&x.shaders, Some(&g)).map(|p| &*Box::leak(Box::new(p)));
    if made.is_none() {
        tracing::warn!(?key, "a console graphics pipeline's host pipeline could not be made for these formats");
    }
    x.variants.insert(key, made);
    made
}

/// Forgets a released pipeline's entry ([`x_host_pipeline`]).
#[cfg(windows)]
fn x_forget(this: This) {
    X_GRAPHICS.lock().unwrap_or_else(|e| e.into_inner()).remove(&(this as usize));
}

/// The vertex and pixel containers [`create_native_graphics`] makes of a
/// record, and its register packet; `None` if a piece cannot be read.
#[cfg(windows)]
fn native_graphics_containers(record: *const u64) -> Option<([Vec<u8>; 2], Vec<u8>, u8)> {
    use victory_shader::native::{HwStage, X_PACKET_PARAMS, X_PACKET_PS_INPUT_ADDR};
    let mut words = [0u8; 13 * 8];
    if !crate::host::read_into(record.cast(), &mut words) {
        return None;
    }
    let w: Vec<u64> = words.as_chunks::<8>().0.iter().map(|c| u64::from_le_bytes(*c)).collect();
    let piece = |p: u64, n: u64| -> Option<Vec<u8>> {
        if p < 0x10000 || n == 0 || n > 1 << 20 {
            return None;
        }
        let mut b = vec![0u8; n as usize];
        crate::host::read_into(p as *const u8, &mut b).then_some(b)
    };
    let packet = piece(w[1], w[2])?;
    let (pc, pm, vc, vm) = (piece(w[5], w[6])?, piece(w[7], w[8])?, piece(w[9], w[10])?, piece(w[11], w[12])?);
    let u32_at = |at: usize| packet.get(at..at + 4).map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]));
    let params = u32_at(X_PACKET_PARAMS)?;
    let input_addr = u32_at(X_PACKET_PS_INPUT_ADDR)?;
    if params > 32 {
        return None;
    }
    Some((
        [
            victory_shader::emit::x_container(HwStage::Vs, &vc, &vm, params, input_addr),
            victory_shader::emit::x_container(HwStage::Ps, &pc, &pm, params, input_addr),
        ],
        packet,
        victory_shader::emit::x_exported_targets(&pc),
    ))
}

/// The container [`create_native_compute`] makes of a record; `None` if a
/// piece cannot be read or does not look as expected.
#[cfg(windows)]
fn native_compute_container(record: *const u64) -> Option<Vec<u8>> {
    let mut words = [0u8; 96];
    if !crate::host::read_into(record.cast(), &mut words) {
        return None;
    }
    let w: Vec<u64> = words.as_chunks::<8>().0.iter().map(|c| u64::from_le_bytes(*c)).collect();
    // (kind, pointer, size) of the four pieces.
    let pieces = [(0u32, w[1], w[2]), (1, w[3], w[4]), (6, w[5], w[6]), (7, w[7], w[8])];
    if pieces[0].2 != 0x1c || pieces.iter().any(|&(_, p, n)| p < 0x10000 || n == 0 || n > 1 << 20) {
        return None;
    }
    let mut blobs = Vec::with_capacity(4);
    for &(kind, p, n) in &pieces {
        let mut b = vec![0u8; n as usize];
        if !crate::host::read_into(p as *const u8, &mut b) {
            return None;
        }
        blobs.push((kind, b));
    }
    // The program metadata starts 0x403 and counts the code's dwords.
    let meta = &blobs[3].1;
    if meta.len() < 12
        || u32::from_le_bytes(meta[0..4].try_into().ok()?) != 0x403
        || u32::from_le_bytes(meta[8..12].try_into().ok()?) as usize * 4 != blobs[2].1.len()
    {
        return None;
    }
    // FSPX: "FSPX", version 1, entry count, size; 16-byte entries; the data.
    let header = 0x10 + 16 * blobs.len();
    let mut fspx = Vec::new();
    fspx.extend_from_slice(b"FSPX");
    fspx.extend_from_slice(&1u32.to_le_bytes());
    fspx.extend_from_slice(&(blobs.len() as u32).to_le_bytes());
    fspx.extend_from_slice(&0u32.to_le_bytes()); // total, set below
    let mut at = header;
    for (kind, b) in &blobs {
        for v in [*kind, at as u32, b.len() as u32, 0] {
            fspx.extend_from_slice(&v.to_le_bytes());
        }
        at = (at + b.len()).next_multiple_of(4);
    }
    for (_, b) in &blobs {
        fspx.extend_from_slice(b);
        fspx.resize(fspx.len().next_multiple_of(4), 0);
    }
    let total = fspx.len() as u32;
    fspx[12..16].copy_from_slice(&total.to_le_bytes());
    // DXBC: "DXBC", digest (the record's hash, twice), version 1.0, size,
    // one part at 0x24: "ACCC", size, data.
    let mut c = Vec::with_capacity(0x2c + fspx.len());
    c.extend_from_slice(b"DXBC");
    c.extend_from_slice(&w[11].to_le_bytes());
    c.extend_from_slice(&w[11].rotate_left(32).to_le_bytes());
    c.extend_from_slice(&1u16.to_le_bytes());
    c.extend_from_slice(&0u16.to_le_bytes());
    c.extend_from_slice(&((0x24 + 8 + fspx.len()) as u32).to_le_bytes());
    c.extend_from_slice(&1u32.to_le_bytes());
    c.extend_from_slice(&0x24u32.to_le_bytes());
    c.extend_from_slice(b"ACCC");
    c.extend_from_slice(&(fspx.len() as u32).to_le_bytes());
    c.extend_from_slice(&fspx);
    // Only a container the translator reads as one compute program.
    let parsed = victory_shader::Container::parse(&c).ok()?;
    let part = parsed.part(victory_shader::FourCC::ACCC)?;
    victory_shader::native::fspx_program(part.data).ok()?;
    Some(c)
}

/// A pipeline described as a stream: its size and the subobjects, each a
/// type then its data, padded to 8 bytes.
#[repr(C)]
pub(crate) struct StreamDesc {
    size: usize,
    stream: *const u8,
}

/// A subobject type's size (type included), and the stage it is if it is a
/// shader. The console numbers amplification and mesh shaders 23 and 24
/// (PC: 24 and 25); its own types from 25 on are not sized yet.
fn subobject(kind: u32) -> Option<(usize, Option<&'static str>)> {
    let stage = |name| Some((24, Some(name)));
    match kind {
        1 => stage("vertex"),
        2 => stage("pixel"),
        3 => stage("domain"),
        4 => stage("hull"),
        5 => stage("geometry"),
        6 => stage("compute"),
        23 => stage("amplification"),
        24 => stage("mesh"),
        0 => Some((16, None)),
        12 | 19 => Some((24, None)),
        7 | 15 => Some((40, None)),
        8 => Some((336, None)),
        10 => Some((48, None)),
        11 => Some((56, None)),
        17 => Some((16, None)),
        21 => Some((64, None)),
        22 => Some((32, None)),
        9 | 13 | 14 | 16 | 18 | 20 => Some((8, None)),
        _ => None,
    }
}

/// Device method: a pipeline from a stream; the shaders are kept, and the
/// graphics state for the host pipeline.
pub(crate) extern "system" fn create_stream(
    _: This,
    desc: *const StreamDesc,
    iid: *const Iid,
    out: *mut This,
) -> HRESULT {
    // SAFETY: the title passes a description (null is tolerated).
    let Some(desc) = (unsafe { desc.as_ref() }) else {
        return E_INVALIDARG;
    };
    if desc.stream.is_null() {
        return E_INVALIDARG;
    }
    let mut shaders = Vec::new();
    #[cfg(windows)]
    let mut graphics = host::GraphicsState::default();
    let mut at = 0;
    while at + 8 <= desc.size {
        // SAFETY: inside the stream the title passes.
        let kind = unsafe { desc.stream.add(at).cast::<u32>().read_unaligned() };
        let Some((size, stage)) = subobject(kind) else {
            tracing::warn!(
                kind,
                at,
                "pipeline subobject of unknown size; the rest is ignored"
            );
            break;
        };
        if let Some(stage) = stage {
            // SAFETY: a shader subobject has its bytecode at +8.
            let code = unsafe { &*desc.stream.add(at + 8).cast::<Bytecode>() };
            shaders.extend(copy(stage, code));
        }
        #[cfg(windows)]
        // SAFETY: a whole subobject of this kind lies at `at`.
        unsafe {
            graphics.read(kind, desc.stream.add(at))
        };
        at += size;
    }
    hand_out(
        shaders,
        #[cfg(windows)]
        Some(Box::new(graphics)),
        iid,
        out,
    )
}

extern "system" fn query(this: This, iid: *const Iid, out: *mut This) -> HRESULT {
    let found = object::is(iid, &PIPELINE_IIDS).then_some(this);
    object::answer(PIPELINE, iid, found, out)
}
extern "system" fn release(this: This) -> u32 {
    let left = object::release_boxed::<Pipeline>(this);
    #[cfg(windows)]
    if left == 0 {
        x_forget(this);
    }
    left
}

/// IUnknown 3, object 4, device child 1, pipeline 3.
static FUNCTIONS: Table<24> = {
    let mut f = object::d3d12_object(object::missing_table::<PIPELINE, 24>());
    f[0] = query as *const ();
    f[2] = release as *const ();
    f[7] = object::parent_device as *const (); // 0x38
    Table(f)
};

#[cfg(windows)]
pub(crate) mod host;
#[cfg(windows)]
pub mod known;
#[cfg(windows)]
mod library;
#[cfg(windows)]
mod make;

/// Lets the pipeline library's mapped file go from memory when no pipeline
/// has loaded for a while (`library::trim`) and trims idle shaders
/// (`trim_shaders`); called by the host's sweep.
#[cfg(windows)]
pub(crate) fn trim_library() {
    library::trim();
    trim_shaders();
}

/// The pipeline library's part of the report when the host device is
/// removed (`library::removal_note`).
#[cfg(windows)]
pub(crate) fn library_removal_note() -> String {
    library::removal_note()
}

/// Keeps compiled host pipelines, and the list of title pipelines to start
/// early, in `dir` (a folder of the cache) across runs.
#[cfg(windows)]
pub fn use_pipeline_cache(dir: std::path::PathBuf) {
    library::use_pipeline_cache(dir);
}

/// Saves the pipeline cache now if anything was added (at the end of a run).
#[cfg(windows)]
pub fn save_pipeline_cache() {
    library::save(true);
}

#[cfg(test)]
mod tests {
    #[cfg(all(windows, feature = "diagnostics"))]
    #[test]
    fn skip_hashes_accepts_full_hashes_only() {
        assert!(super::parse_skip_hashes(" , ").is_empty());
        assert_eq!(
            super::parse_skip_hashes(" 0123456789ABCDEF, 0123456789abcde, xyz, 0011223344556677,"),
            std::collections::HashSet::from([
                "0123456789abcdef".to_owned(),
                "0011223344556677".to_owned(),
            ])
        );
    }

    use super::*;
    use crate::object::{S_OK, slot};

    fn shaders(p: This) -> Vec<(&'static str, Vec<u8>)> {
        pipeline(p)
            .shaders
            .iter()
            .map(|s| (s.stage, s.container.clone()))
            .collect()
    }

    #[test]
    fn pipelines_keep_their_shaders() {
        let (vs, ps) = ([1u8, 2, 3], [4u8; 5]);
        let none = || Bytecode {
            code: std::ptr::null(),
            size: 0,
        };
        let desc = GraphicsHead {
            root: std::ptr::null(),
            stages: [
                Bytecode {
                    code: vs.as_ptr(),
                    size: vs.len(),
                },
                Bytecode {
                    code: ps.as_ptr(),
                    size: ps.len(),
                },
                none(),
                none(),
                none(),
            ],
        };
        let mut p = std::ptr::null();
        assert_eq!(
            create_graphics(std::ptr::null(), &desc, &PIPELINE_IIDS[0], &mut p),
            S_OK
        );
        assert_eq!(
            shaders(p),
            [("vertex", vs.to_vec()), ("pixel", ps.to_vec())]
        );
        // A second pipeline with the same pixel shader shares its container.
        let mut q = std::ptr::null();
        create_graphics(std::ptr::null(), &desc, &PIPELINE_IIDS[0], &mut q);
        assert!(Arc::ptr_eq(
            &pipeline(p).shaders[1],
            &pipeline(q).shaders[1]
        ));
        assert_eq!(slot::<extern "system" fn(This) -> u32>(p, 0x10)(p), 0);
    }

    /// The stream layout the title builds (title+0x86f090): root
    /// signature, five shader slots (the first a mesh shader), blend, sample
    /// mask, rasterizer, depth-stencil 1, sample description, input layout,
    /// topology, render target and depth formats: 0x2b0 bytes.
    #[test]
    fn streams_yield_their_shaders() {
        let (ms, ps) = ([9u8; 7], [4u8; 5]);
        let mut stream = vec![0u8; 0x2b0];
        let mut put = |at: usize, v: u64| stream[at..at + 8].copy_from_slice(&v.to_le_bytes());
        for (at, kind) in [
            (0x10, 24),
            (0x28, 2),
            (0x40, 3),
            (0x58, 4),
            (0x70, 5),
            (0x88, 8),
            (0x1d8, 9),
            (0x1e0, 10),
            (0x210, 21),
            (0x250, 17),
            (0x260, 12),
            (0x278, 14),
            (0x280, 15),
            (0x2a8, 16),
        ] {
            put(at, kind);
        }
        put(0x18, ms.as_ptr() as u64);
        put(0x20, ms.len() as u64);
        put(0x30, ps.as_ptr() as u64);
        put(0x38, ps.len() as u64);
        // Topology type 3 (triangles), one render target of format 28.
        put(0x278, 14 | 3 << 32);
        put(0x280, 15 | 28 << 32);
        put(0x2a0, 1 << 32);
        let desc = StreamDesc {
            size: stream.len(),
            stream: stream.as_ptr(),
        };
        let mut p = std::ptr::null();
        let hr = create_stream(std::ptr::null(), &desc, &PIPELINE_IIDS[0], &mut p);
        assert_eq!(hr, S_OK);
        assert_eq!(shaders(p), [("mesh", ms.to_vec()), ("pixel", ps.to_vec())]);
        #[cfg(windows)]
        {
            let g = pipeline(p).host.graphics.as_deref().unwrap();
            assert_eq!(g.topology.0, 3);
            assert_eq!(
                (g.targets.NumRenderTargets, g.targets.RTFormats[0].0),
                (1, 28)
            );
        }
    }
}
