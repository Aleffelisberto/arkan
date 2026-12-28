//! Frontend libretro mínimo do Arkan.
//!
//! Carrega um core (`.dylib`/`.so`/`.dll`), entrega um jogo a ele e expõe o que o
//! frontend precisa: rodar um frame, pegar o vídeo em RGBA8, drenar o áudio,
//! salvar/carregar estado e SRAM.
//!
//! O libretro usa callbacks C sem ponteiro de contexto, então o estado dos
//! callbacks fica numa thread-local. Consequência: um core ativo por thread
//! (o que já é uma limitação da própria API libretro).

pub mod ffi;
mod pixel;
pub mod vulkan;

pub use pixel::PixelFormat;

use libloading::Library;
use std::cell::RefCell;
use std::ffi::{CStr, CString};
use std::os::raw::{c_char, c_uint, c_void};
use std::path::{Path, PathBuf};

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("falha ao carregar o core: {0}")]
    Load(#[from] libloading::Error),
    #[error("versão da API libretro incompatível: {0}")]
    ApiVersion(u32),
    #[error("o core recusou o jogo")]
    GameRejected,
    #[error("erro de E/S: {0}")]
    Io(#[from] std::io::Error),
    #[error("o core não conseguiu {0} o estado")]
    State(&'static str),
    #[error("caminho inválido: {0}")]
    BadPath(PathBuf),
    #[error("já existe um core ativo nesta thread")]
    Busy,
    #[error("renderização por hardware: {0}")]
    Hw(String),
}

pub type Result<T> = std::result::Result<T, Error>;

/// Botões do joypad libretro (índice do bit no estado de entrada).
pub mod joypad {
    pub const B: u32 = 0;
    pub const Y: u32 = 1;
    pub const SELECT: u32 = 2;
    pub const START: u32 = 3;
    pub const UP: u32 = 4;
    pub const DOWN: u32 = 5;
    pub const LEFT: u32 = 6;
    pub const RIGHT: u32 = 7;
    pub const A: u32 = 8;
    pub const X: u32 = 9;
    pub const L: u32 = 10;
    pub const R: u32 = 11;
    pub const L2: u32 = 12;
    pub const R2: u32 = 13;
    pub const L3: u32 = 14;
    pub const R3: u32 = 15;
}

#[derive(Clone, Copy, Debug)]
pub struct Geometry {
    pub base_width: u32,
    pub base_height: u32,
    pub max_width: u32,
    pub max_height: u32,
    pub aspect_ratio: f32,
}

impl Geometry {
    /// Proporção de exibição; o libretro manda `<= 0` quando é para usar largura/altura.
    pub fn aspect(&self) -> f32 {
        if self.aspect_ratio > 0.0 {
            self.aspect_ratio
        } else {
            self.base_width as f32 / self.base_height.max(1) as f32
        }
    }
}

impl From<ffi::retro_game_geometry> for Geometry {
    fn from(g: ffi::retro_game_geometry) -> Self {
        Self {
            base_width: g.base_width,
            base_height: g.base_height,
            max_width: g.max_width,
            max_height: g.max_height,
            aspect_ratio: g.aspect_ratio,
        }
    }
}

/// Uma região do mapa de memória que o core declarou (`SET_MEMORY_MAPS`), no formato do
/// libretro. Os ponteiros valem enquanto o jogo estiver carregado.
#[derive(Clone, Debug)]
pub struct MemoryDescriptor {
    pub flags: u64,
    pub ptr: *mut u8,
    pub offset: usize,
    pub start: usize,
    pub select: usize,
    pub disconnect: usize,
    pub len: usize,
    pub addrspace: Option<String>,
}

#[derive(Clone, Copy, Debug)]
pub struct Timing {
    pub fps: f64,
    pub sample_rate: f64,
}

#[derive(Clone, Copy, Debug)]
pub struct AvInfo {
    pub geometry: Geometry,
    pub timing: Timing,
}

impl From<ffi::retro_system_av_info> for AvInfo {
    fn from(a: ffi::retro_system_av_info) -> Self {
        Self {
            geometry: a.geometry.into(),
            timing: Timing { fps: a.timing.fps, sample_rate: a.timing.sample_rate },
        }
    }
}

/// Último frame produzido pelo core, em RGBA8 compacto (sem padding).
#[derive(Clone, Default, Debug)]
pub struct Frame {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

/// Informações estáticas de um core.
#[derive(Clone, Debug)]
pub struct CoreInfo {
    pub name: String,
    pub version: String,
    pub extensions: Vec<String>,
    pub need_fullpath: bool,
}

/// Pastas que o core enxerga (BIOS e saves internos do core).
#[derive(Clone, Debug)]
pub struct Dirs {
    pub system: PathBuf,
    pub saves: PathBuf,
}

// ---------------------------------------------------------------------------
// Estado compartilhado com os callbacks C
// ---------------------------------------------------------------------------

/// Quantas portas de controle o Arkan passa ao core (o N64 tem 4; o resto usa 1 ou 2).
pub const PORTS: usize = 4;

struct Ctx {
    pixel_format: PixelFormat,
    frame: Frame,
    frame_dirty: bool,
    audio: Vec<i16>,
    input: [u16; PORTS],
    /// Analógicos por porta: [esquerdo x, esquerdo y, direito x, direito y] (y positivo = para baixo).
    analog: [[i16; 4]; PORTS],
    system_dir: CString,
    save_dir: CString,
    av_update: Option<AvInfo>,
    geometry_update: Option<Geometry>,
    /// Pedido de renderização por hardware (`SET_HW_RENDER`); só Vulkan.
    hw: Option<ffi::retro_hw_render_callback>,
    /// Interface de negociação do contexto Vulkan, se o core mandou uma.
    negotiation: *const vulkan::Negotiation,
    /// Mapa de memória declarado pelo core (para o RetroAchievements).
    memory_maps: Vec<MemoryDescriptor>,
}

thread_local! {
    static CTX: RefCell<Option<Ctx>> = const { RefCell::new(None) };
}

/// Acesso ao contexto a partir de um callback. Nunca entra em pânico:
/// um pânico atravessando a fronteira C abortaria o processo.
fn with_ctx<R>(f: impl FnOnce(&mut Ctx) -> R) -> Option<R> {
    let r = CTX.with(|c| c.try_borrow_mut().ok().and_then(|mut c| c.as_mut().map(f)));
    if r.is_none() && ACTIVE_CORES.load(std::sync::atomic::Ordering::Relaxed) > 0 {
        // O core chamou um callback de outra thread: o estado é por thread e se perderia calado.
        static WARNED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
        if !WARNED.swap(true, std::sync::atomic::Ordering::Relaxed) {
            eprintln!("aviso: o core chamou o frontend de outra thread; a chamada foi ignorada");
        }
    }
    r
}

/// Opções do core: as que o Arkan fixa e os padrões que o core declarou. Os ponteiros
/// devolvidos no GET_VARIABLE apontam para estas CStrings: só são trocadas quando o core
/// redeclara as opções ou outro core é carregado.
#[derive(Default)]
struct Options {
    set: Vec<(CString, CString)>,
    defaults: Vec<(CString, CString)>,
    /// Definições completas (descrição e valores aceitos), para menus e diagnóstico.
    defs: Vec<OptionDef>,
    /// Valores trocados durante o jogo: o core pode ter guardado o ponteiro antigo até a
    /// próxima leitura, então as CStrings antigas ficam vivas até o core ser descarregado.
    old: Vec<CString>,
}

static OPTIONS: std::sync::Mutex<Options> =
    std::sync::Mutex::new(Options { set: Vec::new(), defaults: Vec::new(), defs: Vec::new(), old: Vec::new() });

/// Alguma opção mudou desde a última vez que o core perguntou (`GET_VARIABLE_UPDATE`).
static OPTIONS_UPDATED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Uma opção declarada pelo core.
#[derive(Clone, Debug, Default)]
pub struct OptionDef {
    pub key: String,
    pub desc: String,
    pub info: String,
    /// (valor, rótulo); o rótulo é vazio quando o core não deu um
    pub values: Vec<(String, String)>,
    pub default: String,
}

fn set_defaults(defaults: Vec<(CString, CString)>, defs: Vec<OptionDef>) -> bool {
    let mut o = OPTIONS.lock().unwrap_or_else(|e| e.into_inner());
    let old = std::mem::replace(&mut o.defaults, defaults);
    o.old.extend(old.into_iter().map(|(_, v)| v));
    o.defs = defs;
    true
}

unsafe fn cstr(p: *const c_char) -> String {
    if p.is_null() {
        String::new()
    } else {
        CStr::from_ptr(p).to_string_lossy().into_owned()
    }
}

unsafe fn option_def(key: *const c_char, desc: *const c_char, info: *const c_char, values: &[ffi::retro_core_option_value], default: *const c_char) -> OptionDef {
    let values: Vec<(String, String)> = values.iter().take_while(|v| !v.value.is_null()).map(|v| (cstr(v.value), cstr(v.label))).collect();
    let default = if default.is_null() { values.first().map(|v| v.0.clone()).unwrap_or_default() } else { cstr(default) };
    OptionDef { key: cstr(key), desc: cstr(desc), info: cstr(info), values, default }
}

/// Quantos cores estão carregados no processo (para distinguir "outra thread" de "nenhum core").
static ACTIVE_CORES: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

/// Vibração pedida pelo core, por porta: [motor forte, motor fraco] (0..=65535). Atômicos e
/// fora do contexto por thread: o core de PS2 pede a vibração da thread do EE.
#[allow(clippy::declare_interior_mutable_const)] // só para repetir no array abaixo
const MOTORS: [std::sync::atomic::AtomicU16; 2] = [std::sync::atomic::AtomicU16::new(0), std::sync::atomic::AtomicU16::new(0)];
static RUMBLE: [[std::sync::atomic::AtomicU16; 2]; PORTS] = [MOTORS; PORTS];

unsafe extern "C" fn set_rumble_state(port: c_uint, effect: c_uint, strength: u16) -> bool {
    match RUMBLE.get(port as usize).and_then(|p| p.get(effect as usize)) {
        Some(m) => {
            m.store(strength, std::sync::atomic::Ordering::Relaxed);
            true
        }
        None => false,
    }
}

unsafe extern "C" fn environment(cmd: c_uint, data: *mut c_void) -> bool {
    use ffi::*;

    match cmd {
        ENV_GET_RUMBLE_INTERFACE => {
            if data.is_null() {
                return false;
            }
            (*(data as *mut retro_rumble_interface)).set_rumble_state = set_rumble_state;
            true
        }
        ENV_GET_CAN_DUPE => {
            if data.is_null() {
                return false;
            }
            *(data as *mut bool) = true;
            true
        }
        ENV_SET_PIXEL_FORMAT => {
            if data.is_null() {
                return false;
            }
            match PixelFormat::from_raw(*(data as *const c_uint)) {
                Some(pf) => with_ctx(|c| c.pixel_format = pf).is_some(),
                None => false,
            }
        }
        ENV_GET_SYSTEM_DIRECTORY | ENV_GET_SAVE_DIRECTORY => {
            if data.is_null() {
                return false;
            }
            let p = with_ctx(|c| {
                if cmd == ENV_GET_SYSTEM_DIRECTORY {
                    c.system_dir.as_ptr()
                } else {
                    c.save_dir.as_ptr()
                }
            });
            match p {
                Some(p) => {
                    *(data as *mut *const c_char) = p;
                    true
                }
                None => false,
            }
        }
        ENV_GET_VARIABLE => {
            if data.is_null() {
                return false;
            }
            let var = &mut *(data as *mut retro_variable);
            var.value = std::ptr::null();
            if var.key.is_null() {
                return false;
            }
            let key = CStr::from_ptr(var.key);
            // Global, não por thread: o ParaLLEl PS2 lê opções das threads de trabalho dele.
            let found = {
                let o = OPTIONS.lock().unwrap_or_else(|e| e.into_inner());
                o.set.iter().chain(o.defaults.iter()).find(|(k, _)| k.as_c_str() == key).map(|(_, v)| v.as_ptr())
            };
            match found {
                Some(v) => {
                    var.value = v;
                    true
                }
                None => false,
            }
        }
        ENV_GET_VARIABLE_UPDATE => {
            if data.is_null() {
                return false;
            }
            *(data as *mut bool) = OPTIONS_UPDATED.swap(false, std::sync::atomic::Ordering::AcqRel);
            true
        }
        ENV_SET_SYSTEM_AV_INFO => {
            if data.is_null() {
                return false;
            }
            let av = AvInfo::from(*(data as *const retro_system_av_info));
            with_ctx(|c| c.av_update = Some(av)).is_some()
        }
        ENV_SET_GEOMETRY => {
            if data.is_null() {
                return false;
            }
            let g = Geometry::from(*(data as *const retro_game_geometry));
            with_ctx(|c| c.geometry_update = Some(g)).is_some()
        }
        ENV_SET_HW_RENDER => {
            if data.is_null() {
                return false;
            }
            let cb = &mut *(data as *mut retro_hw_render_callback);
            if cb.context_type != RETRO_HW_CONTEXT_VULKAN || !vulkan::available() {
                return false;
            }
            cb.get_current_framebuffer = Some(hw_current_framebuffer);
            cb.get_proc_address = Some(hw_proc_address);
            let cb = *cb;
            with_ctx(|c| c.hw = Some(cb)).is_some()
        }
        ENV_GET_PREFERRED_HW_RENDER => {
            if data.is_null() {
                return false;
            }
            *(data as *mut c_uint) = RETRO_HW_CONTEXT_VULKAN;
            vulkan::available()
        }
        ENV_GET_HW_RENDER_CONTEXT_NEGOTIATION_INTERFACE_SUPPORT => {
            if data.is_null() {
                return false;
            }
            let n = &mut *(data as *mut retro_hw_render_context_negotiation_interface);
            n.interface_version = if n.interface_type == RETRO_HW_RENDER_CONTEXT_NEGOTIATION_INTERFACE_VULKAN {
                RETRO_HW_RENDER_CONTEXT_NEGOTIATION_INTERFACE_VULKAN_VERSION
            } else {
                0
            };
            true
        }
        ENV_SET_HW_RENDER_CONTEXT_NEGOTIATION_INTERFACE => {
            let n = data as *const vulkan::Negotiation;
            if n.is_null() || (*n).interface_type != RETRO_HW_RENDER_CONTEXT_NEGOTIATION_INTERFACE_VULKAN {
                return false;
            }
            with_ctx(|c| c.negotiation = n).is_some()
        }
        ENV_GET_HW_RENDER_INTERFACE => {
            if data.is_null() {
                return false;
            }
            match vulkan::active() {
                Some(vk) => {
                    *(data as *mut *const c_void) = vk.interface();
                    true
                }
                None => false,
            }
        }
        ENV_SET_HW_SHARED_CONTEXT => true,
        ENV_GET_LOG_INTERFACE => {
            if data.is_null() {
                return false;
            }
            *(data as *mut *const c_void) = arkan_log_printf as *const c_void;
            true
        }
        ENV_GET_CORE_OPTIONS_VERSION => {
            if data.is_null() {
                return false;
            }
            *(data as *mut c_uint) = 2;
            true
        }
        ENV_SET_VARIABLES => {
            // "Descrição; padrão|outro|..." — o padrão é o primeiro valor
            let mut defaults = Vec::new();
            let mut defs = Vec::new();
            let mut v = data as *const retro_variable;
            while !v.is_null() && !(*v).key.is_null() {
                if !(*v).value.is_null() {
                    let text = CStr::from_ptr((*v).value).to_string_lossy();
                    if let Some((desc, vals)) = text.split_once("; ") {
                        let values: Vec<(String, String)> = vals.split('|').map(|x| (x.to_string(), String::new())).collect();
                        if let Some(Ok(val)) = values.first().map(|f| CString::new(f.0.as_str())) {
                            defaults.push((CStr::from_ptr((*v).key).to_owned(), val));
                        }
                        let default = values.first().map(|f| f.0.clone()).unwrap_or_default();
                        defs.push(OptionDef { key: cstr((*v).key), desc: desc.to_string(), info: String::new(), values, default });
                    }
                }
                v = v.add(1);
            }
            set_defaults(defaults, defs)
        }
        ENV_SET_CORE_OPTIONS => !data.is_null() && set_defaults_v1(data as *const retro_core_option_definition),
        ENV_SET_CORE_OPTIONS_INTL => {
            !data.is_null() && set_defaults_v1((*(data as *const retro_core_options_intl)).us)
        }
        ENV_SET_CORE_OPTIONS_V2 => !data.is_null() && set_defaults_v2(data as *const retro_core_options_v2),
        ENV_SET_CORE_OPTIONS_V2_INTL => {
            !data.is_null() && set_defaults_v2((*(data as *const retro_core_options_v2_intl)).us)
        }
        ENV_SET_CORE_OPTIONS_DISPLAY | ENV_SET_CORE_OPTIONS_UPDATE_DISPLAY_CALLBACK => true,
        ENV_SET_MEMORY_MAPS => {
            if data.is_null() {
                return false;
            }
            let map = &*(data as *const retro_memory_map);
            let mut out = Vec::new();
            if !map.descriptors.is_null() {
                for d in std::slice::from_raw_parts(map.descriptors, map.num_descriptors as usize) {
                    out.push(MemoryDescriptor {
                        flags: d.flags,
                        ptr: d.ptr as *mut u8,
                        offset: d.offset,
                        start: d.start,
                        select: d.select,
                        disconnect: d.disconnect,
                        len: d.len,
                        addrspace: (!d.addrspace.is_null()).then(|| lossy(d.addrspace)),
                    });
                }
            }
            with_ctx(|c| c.memory_maps = out).is_some()
        }
        ENV_SET_INPUT_DESCRIPTORS | ENV_SET_CONTROLLER_INFO | ENV_SET_SUPPORT_NO_GAME | ENV_SET_PERFORMANCE_LEVEL => true,
        _ => false,
    }
}

extern "C" {
    /// `csrc/log.c`: formata a mensagem do core e chama `arkan_log_line`.
    fn arkan_log_printf(level: c_uint, fmt: *const c_char, ...);
}

/// Mensagens do core. Por padrão só avisos e erros; `ARKAN_LOG=debug` mostra tudo.
#[no_mangle]
unsafe extern "C" fn arkan_log_line(level: c_uint, msg: *const c_char) {
    static MIN: std::sync::OnceLock<c_uint> = std::sync::OnceLock::new();
    let min = *MIN.get_or_init(|| match std::env::var("ARKAN_LOG").as_deref() {
        Ok("debug") => 0,
        Ok("info") => 1,
        _ => 2,
    });
    if level < min || msg.is_null() {
        return;
    }
    let tag = ["debug", "info", "aviso", "erro"].get(level as usize).copied().unwrap_or("?");
    eprint!("[core {tag}] {}", CStr::from_ptr(msg).to_string_lossy());
}

/// Chama uma função do core sem argumentos protegendo os registradores que ela deveria
/// preservar e às vezes não preserva. No arm64, d8–d15 são "callee-saved" (o chamado devolve
/// como recebeu), e o Rust deixa constantes neles entre uma volta e outra de um laço. O
/// recompilador do Mupen64Plus-Next os usa sem restaurar: depois de um quadro, uma constante
/// virava zero (uma divisão por 1e9 dava infinito). Declarados como sobrescritos aqui, o
/// compilador os salva e restaura em volta da chamada.
#[cfg(target_arch = "aarch64")]
unsafe fn call_guarded(f: unsafe extern "C" fn()) {
    std::arch::asm!(
        "blr {f}",
        f = in(reg) f,
        clobber_abi("C"),
        out("d8") _, out("d9") _, out("d10") _, out("d11") _,
        out("d12") _, out("d13") _, out("d14") _, out("d15") _,
    );
}
#[cfg(not(target_arch = "aarch64"))]
unsafe fn call_guarded(f: unsafe extern "C" fn()) {
    f()
}

unsafe extern "C" fn hw_current_framebuffer() -> usize {
    0
}

unsafe extern "C" fn hw_proc_address(_sym: *const c_char) -> *const c_void {
    std::ptr::null()
}

/// Padrão de uma opção: `default_value`, ou o primeiro valor da lista.
unsafe fn option_default(key: *const c_char, values: &[ffi::retro_core_option_value], default: *const c_char) -> Option<(CString, CString)> {
    let val = if default.is_null() { values.first()?.value } else { default };
    (!key.is_null() && !val.is_null()).then(|| (CStr::from_ptr(key).to_owned(), CStr::from_ptr(val).to_owned()))
}

unsafe fn set_defaults_v1(mut d: *const ffi::retro_core_option_definition) -> bool {
    let mut defaults = Vec::new();
    let mut defs = Vec::new();
    while !d.is_null() && !(*d).key.is_null() {
        defaults.extend(option_default((*d).key, &(*d).values, (*d).default_value));
        defs.push(option_def((*d).key, (*d).desc, (*d).info, &(*d).values, (*d).default_value));
        d = d.add(1);
    }
    set_defaults(defaults, defs)
}

unsafe fn set_defaults_v2(opts: *const ffi::retro_core_options_v2) -> bool {
    if opts.is_null() {
        return false;
    }
    let mut d = (*opts).definitions;
    let mut defaults = Vec::new();
    let mut defs = Vec::new();
    while !d.is_null() && !(*d).key.is_null() {
        defaults.extend(option_default((*d).key, &(*d).values, (*d).default_value));
        defs.push(option_def((*d).key, (*d).desc, (*d).info, &(*d).values, (*d).default_value));
        d = d.add(1);
    }
    set_defaults(defaults, defs)
}

unsafe extern "C" fn video_refresh(data: *const c_void, width: c_uint, height: c_uint, pitch: usize) {
    // NULL = frame repetido; -1 = a imagem passada em `set_image` (Vulkan).
    if data.is_null() || width == 0 || height == 0 {
        return;
    }
    if data as usize == usize::MAX {
        if let Some(vk) = vulkan::active() {
            with_ctx(|c| {
                if vk.readback(width, height, &mut c.frame) {
                    c.frame_dirty = true;
                }
            });
        }
        return;
    }
    with_ctx(|c| {
        let bpp = c.pixel_format.bytes_per_pixel();
        let len = pitch * (height as usize - 1) + width as usize * bpp;
        let src = std::slice::from_raw_parts(data as *const u8, len);
        pixel::convert(c.pixel_format, src, width, height, pitch, &mut c.frame);
        c.frame_dirty = true;
    });
}

unsafe extern "C" fn audio_sample(left: i16, right: i16) {
    with_ctx(|c| c.audio.extend_from_slice(&[left, right]));
}

unsafe extern "C" fn audio_sample_batch(data: *const i16, frames: usize) -> usize {
    if data.is_null() {
        return 0;
    }
    let samples = std::slice::from_raw_parts(data, frames * 2);
    with_ctx(|c| c.audio.extend_from_slice(samples));
    frames
}

unsafe extern "C" fn input_poll() {}

unsafe extern "C" fn input_state(port: c_uint, device: c_uint, index: c_uint, id: c_uint) -> i16 {
    if port as usize >= PORTS {
        return 0;
    }
    if device & ffi::RETRO_DEVICE_MASK == ffi::RETRO_DEVICE_ANALOG {
        // index 2 = botões analógicos (pressão): sem sensor, apertado vale o máximo
        if index == 2 {
            return with_ctx(|c| if id < 16 && (c.input[port as usize] >> id) & 1 != 0 { 0x7fff } else { 0 }).unwrap_or(0);
        }
        // index 0 = analógico esquerdo, 1 = direito; id 0 = x, 1 = y
        if index > 1 || id > 1 {
            return 0;
        }
        return with_ctx(|c| c.analog[port as usize][(index * 2 + id) as usize]).unwrap_or(0);
    }
    if device & ffi::RETRO_DEVICE_MASK != ffi::RETRO_DEVICE_JOYPAD {
        return 0;
    }
    with_ctx(|c| {
        let bits = c.input[port as usize];
        if id == ffi::RETRO_DEVICE_ID_JOYPAD_MASK {
            bits as i16
        } else if id < 16 {
            ((bits >> id) & 1) as i16
        } else {
            0
        }
    })
    .unwrap_or(0)
}

// ---------------------------------------------------------------------------
// Símbolos do core
// ---------------------------------------------------------------------------

type FnVoid = unsafe extern "C" fn();

struct Api {
    init: FnVoid,
    deinit: FnVoid,
    api_version: unsafe extern "C" fn() -> c_uint,
    get_system_info: unsafe extern "C" fn(*mut ffi::retro_system_info),
    get_system_av_info: unsafe extern "C" fn(*mut ffi::retro_system_av_info),
    set_environment: unsafe extern "C" fn(ffi::retro_environment_t),
    set_video_refresh: unsafe extern "C" fn(ffi::retro_video_refresh_t),
    set_audio_sample: unsafe extern "C" fn(ffi::retro_audio_sample_t),
    set_audio_sample_batch: unsafe extern "C" fn(ffi::retro_audio_sample_batch_t),
    set_input_poll: unsafe extern "C" fn(ffi::retro_input_poll_t),
    set_input_state: unsafe extern "C" fn(ffi::retro_input_state_t),
    set_controller_port_device: unsafe extern "C" fn(c_uint, c_uint),
    reset: FnVoid,
    run: FnVoid,
    serialize_size: unsafe extern "C" fn() -> usize,
    serialize: unsafe extern "C" fn(*mut c_void, usize) -> bool,
    unserialize: unsafe extern "C" fn(*const c_void, usize) -> bool,
    load_game: unsafe extern "C" fn(*const ffi::retro_game_info) -> bool,
    unload_game: FnVoid,
    get_memory_data: unsafe extern "C" fn(c_uint) -> *mut c_void,
    get_memory_size: unsafe extern "C" fn(c_uint) -> usize,
}

unsafe fn sym<T: Copy>(lib: &Library, name: &[u8]) -> Result<T> {
    Ok(*lib.get::<T>(name)?)
}

impl Api {
    unsafe fn load(lib: &Library) -> Result<Self> {
        Ok(Self {
            init: sym(lib, b"retro_init\0")?,
            deinit: sym(lib, b"retro_deinit\0")?,
            api_version: sym(lib, b"retro_api_version\0")?,
            get_system_info: sym(lib, b"retro_get_system_info\0")?,
            get_system_av_info: sym(lib, b"retro_get_system_av_info\0")?,
            set_environment: sym(lib, b"retro_set_environment\0")?,
            set_video_refresh: sym(lib, b"retro_set_video_refresh\0")?,
            set_audio_sample: sym(lib, b"retro_set_audio_sample\0")?,
            set_audio_sample_batch: sym(lib, b"retro_set_audio_sample_batch\0")?,
            set_input_poll: sym(lib, b"retro_set_input_poll\0")?,
            set_input_state: sym(lib, b"retro_set_input_state\0")?,
            set_controller_port_device: sym(lib, b"retro_set_controller_port_device\0")?,
            reset: sym(lib, b"retro_reset\0")?,
            run: sym(lib, b"retro_run\0")?,
            serialize_size: sym(lib, b"retro_serialize_size\0")?,
            serialize: sym(lib, b"retro_serialize\0")?,
            unserialize: sym(lib, b"retro_unserialize\0")?,
            load_game: sym(lib, b"retro_load_game\0")?,
            unload_game: sym(lib, b"retro_unload_game\0")?,
            get_memory_data: sym(lib, b"retro_get_memory_data\0")?,
            get_memory_size: sym(lib, b"retro_get_memory_size\0")?,
        })
    }

    /// Registra os callbacks e chama `retro_init`, na ordem que a spec pede.
    unsafe fn init(&self) {
        (self.set_environment)(environment);
        (self.set_video_refresh)(video_refresh);
        (self.set_audio_sample)(audio_sample);
        (self.set_audio_sample_batch)(audio_sample_batch);
        (self.set_input_poll)(input_poll);
        (self.set_input_state)(input_state);
        (self.init)();
    }

    unsafe fn info(&self) -> CoreInfo {
        let mut si: ffi::retro_system_info = std::mem::zeroed();
        (self.get_system_info)(&mut si);
        CoreInfo {
            name: lossy(si.library_name),
            version: lossy(si.library_version),
            extensions: lossy(si.valid_extensions)
                .split('|')
                .filter(|s| !s.is_empty())
                .map(str::to_owned)
                .collect(),
            need_fullpath: si.need_fullpath,
        }
    }
}

unsafe fn lossy(p: *const c_char) -> String {
    if p.is_null() {
        String::new()
    } else {
        CStr::from_ptr(p).to_string_lossy().into_owned()
    }
}

/// Escreve num temporário ao lado e renomeia por cima.
fn write_atomic(path: &Path, data: &[u8]) -> std::io::Result<()> {
    use std::io::Write;
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let tmp = path.with_file_name(format!(".{}.{}.tmp", path.file_name().map(|n| n.to_string_lossy()).unwrap_or_default(), std::process::id()));
    let mut f = std::fs::File::create(&tmp)?;
    f.write_all(data)?;
    f.sync_all()?;
    drop(f);
    std::fs::rename(&tmp, path).inspect_err(|_| {
        let _ = std::fs::remove_file(&tmp);
    })
}

fn cstring(p: &Path) -> Result<CString> {
    CString::new(p.to_string_lossy().as_bytes()).map_err(|_| Error::BadPath(p.to_owned()))
}

fn install_ctx(dirs: &Dirs) -> Result<()> {
    if CTX.with(|c| c.borrow().is_some()) {
        return Err(Error::Busy);
    }
    *OPTIONS.lock().unwrap_or_else(|e| e.into_inner()) = Options::default();
    OPTIONS_UPDATED.store(false, std::sync::atomic::Ordering::Release);
    std::fs::create_dir_all(&dirs.system)?;
    std::fs::create_dir_all(&dirs.saves)?;
    let ctx = Ctx {
        pixel_format: PixelFormat::Rgb1555,
        frame: Frame::default(),
        frame_dirty: false,
        audio: Vec::with_capacity(8192),
        input: [0; PORTS],
        analog: [[0; 4]; PORTS],
        system_dir: cstring(&dirs.system)?,
        save_dir: cstring(&dirs.saves)?,
        av_update: None,
        geometry_update: None,
        hw: None,
        negotiation: std::ptr::null(),
        memory_maps: Vec::new(),
    };
    CTX.with(|c| *c.borrow_mut() = Some(ctx));
    Ok(())
}

fn clear_ctx() {
    CTX.with(|c| *c.borrow_mut() = None);
}

// ---------------------------------------------------------------------------
// Core
// ---------------------------------------------------------------------------

/// Um core libretro com um jogo carregado.
pub struct Core {
    api: Api,
    av: AvInfo,
    info: CoreInfo,
    _rom_data: Option<Vec<u8>>,
    _rom_path: Option<CString>,
    /// Contexto Vulkan e o pedido do core, quando ele renderiza por hardware.
    hw: Option<(Box<vulkan::Vulkan>, ffi::retro_hw_render_callback)>,
    /// O core mudou fps ou taxa de áudio desde a última consulta.
    timing_changed: bool,
    /// O estado do core é por thread: o `Core` não pode mudar de thread.
    _not_send: std::marker::PhantomData<*const ()>,
    // Declarado por último: a biblioteca é descarregada depois de tudo acima.
    _lib: Library,
}

impl Core {
    /// Abre o core só para ler nome, versão e extensões aceitas.
    pub fn probe(core_path: &Path, dirs: &Dirs) -> Result<CoreInfo> {
        install_ctx(dirs)?;
        let res = (|| unsafe {
            let lib = Library::new(core_path)?;
            let api = Api::load(&lib)?;
            let v = (api.api_version)();
            if v != ffi::RETRO_API_VERSION {
                return Err(Error::ApiVersion(v));
            }
            api.init();
            let info = api.info();
            (api.deinit)();
            Ok(info)
        })();
        clear_ctx();
        res
    }

    /// Carrega o core e entrega o jogo a ele.
    pub fn load(core_path: &Path, rom_path: &Path, dirs: &Dirs) -> Result<Core> {
        Self::load_with_options(core_path, rom_path, dirs, &[])
    }

    /// Como [`Core::load`], com opções do core (ex.: `swanstation_GPU_Renderer` = `Software`).
    pub fn load_with_options(core_path: &Path, rom_path: &Path, dirs: &Dirs, options: &[(&str, &str)]) -> Result<Core> {
        Self::load_content(core_path, Some(rom_path), dirs, options)
    }

    /// Como [`Core::load_with_options`]; sem jogo (`None`), o core sobe sozinho, se aceitar
    /// (ex.: o menu da BIOS do PS2).
    pub fn load_content(core_path: &Path, rom_path: Option<&Path>, dirs: &Dirs, options: &[(&str, &str)]) -> Result<Core> {
        install_ctx(dirs)?;
        let opts = options
            .iter()
            .filter_map(|(k, v)| Some((CString::new(*k).ok()?, CString::new(*v).ok()?)))
            .collect();
        OPTIONS.lock().unwrap_or_else(|e| e.into_inner()).set = opts;
        let res = unsafe { Self::load_inner(core_path, rom_path) };
        if res.is_err() {
            clear_ctx();
        }
        res
    }

    unsafe fn load_inner(core_path: &Path, rom_path: Option<&Path>) -> Result<Core> {
        let lib = Library::new(core_path)?;
        let api = Api::load(&lib)?;
        let v = (api.api_version)();
        if v != ffi::RETRO_API_VERSION {
            return Err(Error::ApiVersion(v));
        }
        // Tudo o que pode falhar antes do retro_init: um erro depois dele deixaria o core
        // iniciado (às vezes com threads rodando) e a biblioteca seria descarregada.
        let rom_path_c = rom_path.map(cstring).transpose()?;
        let info = api.info(); // retro_get_system_info pode ser chamada antes do init
        let rom_data = match rom_path {
            Some(p) if !info.need_fullpath => Some(std::fs::read(p)?),
            _ => None,
        };
        api.init();
        let game = ffi::retro_game_info {
            path: rom_path_c.as_ref().map_or(std::ptr::null(), |p| p.as_ptr()),
            data: rom_data.as_ref().map_or(std::ptr::null(), |d| d.as_ptr() as *const c_void),
            size: rom_data.as_ref().map_or(0, Vec::len),
            meta: std::ptr::null(),
        };
        let game_ptr = if rom_path.is_some() { &game as *const ffi::retro_game_info } else { std::ptr::null() };
        if !(api.load_game)(game_ptr) {
            (api.deinit)();
            return Err(Error::GameRejected);
        }

        // Renderização por hardware: o contexto nasce depois do load_game e o core é avisado
        // pelo context_reset, como no RetroArch.
        let mut hw = None;
        if let Some((cb, nego)) = with_ctx(|c| c.hw.map(|cb| (cb, c.negotiation))).flatten() {
            let mut vk = match vulkan::Vulkan::create(nego.as_ref()) {
                Ok(vk) => vk,
                Err(e) => {
                    (api.unload_game)();
                    (api.deinit)();
                    return Err(Error::Hw(e));
                }
            };
            vk.activate();
            if let Some(reset) = cb.context_reset {
                reset();
            }
            hw = Some((vk, cb));
        }

        let mut av: ffi::retro_system_av_info = std::mem::zeroed();
        (api.get_system_av_info)(&mut av);
        (api.set_controller_port_device)(0, ffi::RETRO_DEVICE_JOYPAD);

        ACTIVE_CORES.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        for m in RUMBLE.iter().flatten() {
            m.store(0, std::sync::atomic::Ordering::Relaxed);
        }
        Ok(Core {
            api,
            av: av.into(),
            info,
            _rom_data: rom_data,
            _rom_path: rom_path_c,
            hw,
            timing_changed: false,
            _not_send: std::marker::PhantomData,
            _lib: lib,
        })
    }

    pub fn info(&self) -> &CoreInfo {
        &self.info
    }

    /// `true` uma vez depois que o core mudou fps ou taxa de áudio (ex.: jogo PAL a 50 fps
    /// depois da BIOS a 59,94): o frontend refaz o relógio e o áudio.
    pub fn take_timing_changed(&mut self) -> bool {
        std::mem::take(&mut self.timing_changed)
    }

    /// Mapa de memória declarado pelo core (`SET_MEMORY_MAPS`), se houver.
    pub fn memory_maps(&self) -> Vec<MemoryDescriptor> {
        with_ctx(|c| c.memory_maps.clone()).unwrap_or_default()
    }

    /// Opções que o core declarou, com descrição e valores aceitos.
    pub fn option_defs(&self) -> Vec<OptionDef> {
        OPTIONS.lock().unwrap_or_else(|e| e.into_inner()).defs.clone()
    }

    /// Valor atual de uma opção (o que o Arkan fixou ou o padrão do core).
    pub fn option(&self, key: &str) -> Option<String> {
        let o = OPTIONS.lock().unwrap_or_else(|e| e.into_inner());
        o.set.iter().chain(o.defaults.iter()).find(|(k, _)| k.to_bytes() == key.as_bytes()).map(|(_, v)| v.to_string_lossy().into_owned())
    }

    /// Troca uma opção com o jogo rodando; o core vê a mudança no próximo
    /// `GET_VARIABLE_UPDATE` (normalmente no frame seguinte).
    pub fn set_option(&mut self, key: &str, value: &str) {
        let (Ok(k), Ok(v)) = (CString::new(key), CString::new(value)) else { return };
        let mut o = OPTIONS.lock().unwrap_or_else(|e| e.into_inner());
        match o.set.iter().position(|(ok, _)| *ok == k) {
            Some(i) => {
                let old = std::mem::replace(&mut o.set[i].1, v);
                o.old.push(old);
            }
            None => o.set.push((k, v)),
        }
        OPTIONS_UPDATED.store(true, std::sync::atomic::Ordering::Release);
    }

    /// O core renderiza pela GPU (contexto Vulkan do Arkan)?
    pub fn hardware_rendered(&self) -> bool {
        self.hw.is_some()
    }

    pub fn av(&self) -> AvInfo {
        self.av
    }

    /// Liga um controle comum nas portas 2 até `n` (a 1 já vem ligada), para jogar a dois ou
    /// mais.
    pub fn connect_ports(&mut self, n: usize) {
        for port in 1..n.min(PORTS) {
            unsafe { (self.api.set_controller_port_device)(port as c_uint, ffi::RETRO_DEVICE_JOYPAD) };
        }
    }

    /// Analógicos para os próximos frames: por porta, [esq. x, esq. y, dir. x, dir. y].
    pub fn set_analog(&mut self, analog: [[i16; 4]; PORTS]) {
        with_ctx(|c| c.analog = analog);
    }

    /// Vibração que o core pediu para a porta (0 a 3): (motor forte, motor fraco).
    pub fn rumble(&self, port: usize) -> (u16, u16) {
        let p = &RUMBLE[port.min(PORTS - 1)];
        (p[0].load(std::sync::atomic::Ordering::Relaxed), p[1].load(std::sync::atomic::Ordering::Relaxed))
    }

    /// Roda um frame de emulação com o estado dos botões de cada porta.
    pub fn run_frame(&mut self, input: [u16; PORTS]) {
        with_ctx(|c| c.input = input);
        unsafe { call_guarded(self.api.run) };
        if let Some((av, g)) = with_ctx(|c| (c.av_update.take(), c.geometry_update.take())) {
            if let Some(av) = av {
                self.timing_changed |= av.timing.fps != self.av.timing.fps || av.timing.sample_rate != self.av.timing.sample_rate;
                self.av = av;
            }
            if let Some(g) = g {
                self.av.geometry = g;
            }
        }
    }

    /// Chama `f` com o frame mais recente, se o core produziu um novo desde a última chamada.
    pub fn with_new_frame(&mut self, f: impl FnOnce(&Frame)) -> bool {
        with_ctx(|c| {
            if c.frame_dirty {
                c.frame_dirty = false;
                f(&c.frame);
                true
            } else {
                false
            }
        })
        .unwrap_or(false)
    }

    /// Move as amostras de áudio (i16 estéreo intercalado) acumuladas para `out`.
    pub fn drain_audio(&mut self, out: &mut Vec<i16>) {
        with_ctx(|c| out.append(&mut c.audio));
    }

    pub fn reset(&mut self) {
        unsafe { (self.api.reset)() }
    }

    pub fn save_state(&mut self) -> Result<Vec<u8>> {
        let size = unsafe { (self.api.serialize_size)() };
        if size == 0 {
            return Err(Error::State("salvar"));
        }
        let mut buf = vec![0u8; size];
        if unsafe { (self.api.serialize)(buf.as_mut_ptr() as *mut c_void, size) } {
            Ok(buf)
        } else {
            Err(Error::State("salvar"))
        }
    }

    pub fn load_state(&mut self, data: &[u8]) -> Result<()> {
        if unsafe { (self.api.unserialize)(data.as_ptr() as *const c_void, data.len()) } {
            Ok(())
        } else {
            Err(Error::State("carregar"))
        }
    }

    /// Região de memória exposta pelo core (ponteiro e tamanho), para o
    /// RetroAchievements ler. `id`: 0 = SRAM do cartucho, 2 = RAM do sistema.
    /// O ponteiro fica válido enquanto o jogo estiver carregado.
    pub fn memory_region(&self, id: u32) -> Option<(*mut u8, usize)> {
        unsafe {
            let size = (self.api.get_memory_size)(id);
            let ptr = (self.api.get_memory_data)(id) as *mut u8;
            (size > 0 && !ptr.is_null()).then_some((ptr, size))
        }
    }

    fn sram(&mut self) -> Option<&mut [u8]> {
        unsafe {
            let size = (self.api.get_memory_size)(ffi::RETRO_MEMORY_SAVE_RAM);
            let ptr = (self.api.get_memory_data)(ffi::RETRO_MEMORY_SAVE_RAM) as *mut u8;
            (size > 0 && !ptr.is_null()).then(|| std::slice::from_raw_parts_mut(ptr, size))
        }
    }

    /// Grava a SRAM (o "save" do cartucho) se o jogo tiver uma. A escrita é atômica
    /// (arquivo temporário + rename): uma queda no meio não corrompe o save anterior.
    pub fn save_sram(&mut self, path: &Path) -> Result<bool> {
        match self.sram() {
            Some(mem) => {
                let data = mem.to_vec();
                write_atomic(path, &data)?;
                Ok(true)
            }
            None => Ok(false),
        }
    }

    /// Cópia da SRAM, para o frontend saber se ela mudou desde a última gravação.
    pub fn sram_snapshot(&mut self) -> Option<Vec<u8>> {
        self.sram().map(|m| m.to_vec())
    }

    pub fn load_sram(&mut self, path: &Path) -> Result<bool> {
        if !path.exists() {
            return Ok(false);
        }
        let data = std::fs::read(path)?;
        match self.sram() {
            Some(mem) => {
                let n = mem.len().min(data.len());
                mem[..n].copy_from_slice(&data[..n]);
                Ok(true)
            }
            None => Ok(false),
        }
    }
}

impl Drop for Core {
    fn drop(&mut self) {
        let hw = self.hw.take();
        unsafe {
            if let Some(destroy) = hw.as_ref().and_then(|(_, cb)| cb.context_destroy) {
                destroy();
            }
            (self.api.unload_game)();
            (self.api.deinit)();
        }
        // o device é destruído depois que o core soltou tudo o que criou nele
        drop(hw);
        clear_ctx();
        ACTIVE_CORES.fetch_sub(1, std::sync::atomic::Ordering::Relaxed);
    }
}
