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

struct Ctx {
    pixel_format: PixelFormat,
    frame: Frame,
    frame_dirty: bool,
    audio: Vec<i16>,
    input: [u16; 2],
    /// Analógicos por porta: [esquerdo x, esquerdo y, direito x, direito y] (y positivo = para baixo).
    analog: [[i16; 4]; 2],
    system_dir: CString,
    save_dir: CString,
    av_update: Option<AvInfo>,
    geometry_update: Option<Geometry>,
    /// Opções do core definidas pelo Arkan (chave, valor); o resto fica no padrão do core.
    options: Vec<(CString, CString)>,
}

thread_local! {
    static CTX: RefCell<Option<Ctx>> = const { RefCell::new(None) };
}

/// Acesso ao contexto a partir de um callback. Nunca entra em pânico:
/// um pânico atravessando a fronteira C abortaria o processo.
fn with_ctx<R>(f: impl FnOnce(&mut Ctx) -> R) -> Option<R> {
    CTX.with(|c| c.try_borrow_mut().ok().and_then(|mut c| c.as_mut().map(f)))
}

unsafe extern "C" fn environment(cmd: c_uint, data: *mut c_void) -> bool {
    use ffi::*;
    match cmd {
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
            let found = with_ctx(|c| c.options.iter().find(|(k, _)| k.as_c_str() == key).map(|(_, v)| v.as_ptr())).flatten();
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
            *(data as *mut bool) = false;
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
        ENV_SET_INPUT_DESCRIPTORS
        | ENV_SET_CONTROLLER_INFO
        | ENV_SET_VARIABLES
        | ENV_SET_SUPPORT_NO_GAME
        | ENV_SET_PERFORMANCE_LEVEL
        | ENV_SET_MEMORY_MAPS => true,
        _ => false,
    }
}

unsafe extern "C" fn video_refresh(data: *const c_void, width: c_uint, height: c_uint, pitch: usize) {
    // NULL = frame repetido; -1 = framebuffer de hardware (não suportado aqui).
    if data.is_null() || data as usize == usize::MAX || width == 0 || height == 0 {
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
    if port > 1 {
        return 0;
    }
    if device & ffi::RETRO_DEVICE_MASK == ffi::RETRO_DEVICE_ANALOG {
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

fn cstring(p: &Path) -> Result<CString> {
    CString::new(p.to_string_lossy().as_bytes()).map_err(|_| Error::BadPath(p.to_owned()))
}

fn install_ctx(dirs: &Dirs) -> Result<()> {
    if CTX.with(|c| c.borrow().is_some()) {
        return Err(Error::Busy);
    }
    std::fs::create_dir_all(&dirs.system)?;
    std::fs::create_dir_all(&dirs.saves)?;
    let ctx = Ctx {
        pixel_format: PixelFormat::Rgb1555,
        frame: Frame::default(),
        frame_dirty: false,
        audio: Vec::with_capacity(8192),
        input: [0; 2],
        analog: [[0; 4]; 2],
        system_dir: cstring(&dirs.system)?,
        save_dir: cstring(&dirs.saves)?,
        av_update: None,
        geometry_update: None,
        options: Vec::new(),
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
    _rom_path: CString,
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
        install_ctx(dirs)?;
        let opts = options
            .iter()
            .filter_map(|(k, v)| Some((CString::new(*k).ok()?, CString::new(*v).ok()?)))
            .collect();
        with_ctx(|c| c.options = opts);
        let res = unsafe { Self::load_inner(core_path, rom_path) };
        if res.is_err() {
            clear_ctx();
        }
        res
    }

    unsafe fn load_inner(core_path: &Path, rom_path: &Path) -> Result<Core> {
        let lib = Library::new(core_path)?;
        let api = Api::load(&lib)?;
        let v = (api.api_version)();
        if v != ffi::RETRO_API_VERSION {
            return Err(Error::ApiVersion(v));
        }
        api.init();
        let info = api.info();

        let rom_path_c = cstring(rom_path)?;
        let rom_data = if info.need_fullpath { None } else { Some(std::fs::read(rom_path)?) };
        let game = ffi::retro_game_info {
            path: rom_path_c.as_ptr(),
            data: rom_data.as_ref().map_or(std::ptr::null(), |d| d.as_ptr() as *const c_void),
            size: rom_data.as_ref().map_or(0, Vec::len),
            meta: std::ptr::null(),
        };
        if !(api.load_game)(&game) {
            (api.deinit)();
            return Err(Error::GameRejected);
        }

        let mut av: ffi::retro_system_av_info = std::mem::zeroed();
        (api.get_system_av_info)(&mut av);
        (api.set_controller_port_device)(0, ffi::RETRO_DEVICE_JOYPAD);

        Ok(Core { api, av: av.into(), info, _rom_data: rom_data, _rom_path: rom_path_c, _lib: lib })
    }

    pub fn info(&self) -> &CoreInfo {
        &self.info
    }

    pub fn av(&self) -> AvInfo {
        self.av
    }

    /// Roda um frame de emulação com o estado dos botões das portas 1 e 2.
    /// Analógicos para os próximos frames: por porta, [esq. x, esq. y, dir. x, dir. y].
    pub fn set_analog(&mut self, analog: [[i16; 4]; 2]) {
        with_ctx(|c| c.analog = analog);
    }

    pub fn run_frame(&mut self, input: [u16; 2]) {
        with_ctx(|c| c.input = input);
        unsafe { (self.api.run)() };
        if let Some((av, g)) = with_ctx(|c| (c.av_update.take(), c.geometry_update.take())) {
            if let Some(av) = av {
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

    /// Grava a SRAM (o "save" do cartucho) se o jogo tiver uma.
    pub fn save_sram(&mut self, path: &Path) -> Result<bool> {
        match self.sram() {
            Some(mem) => {
                let data = mem.to_vec();
                std::fs::write(path, data)?;
                Ok(true)
            }
            None => Ok(false),
        }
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
        unsafe {
            (self.api.unload_game)();
            (self.api.deinit)();
        }
        clear_ctx();
    }
}
