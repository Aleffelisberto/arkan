//! RetroAchievements no Arkan, em modo casual.
//!
//! - [`Account`]: a conta do usuário (nome e token, nunca a senha), gravada em
//!   `<dados>/retroachievements.json`. O hub faz o login com senha uma vez via
//!   [`login_with_password`]; o runtime usa só o token.
//! - [`Session`]: acompanha as conquistas durante o jogo usando o `rc_client`
//!   da rcheevos. O hash do jogo e as requisições HTTP rodam em threads; os
//!   resultados e os eventos são entregues na thread do jogo em [`Session::pump`].
//!
//! Consoles: SNES, PS1, N64, GBA, PS2 e PSP ([`Console`]). A memória do console é
//! montada pelo `rc_libretro.c` da própria rcheevos a partir do que o core
//! expõe ([`Memory`]), do mesmo jeito que o RetroArch faz.
//!
//! O hardcore fica sempre desligado até o Arkan ser aprovado pelo
//! RetroAchievements (veja docs/decisoes.md).

mod ffi;
mod offline;

pub use offline::{flush_pending, load_pending, Flushed, Pending};

use serde::{Deserialize, Serialize};
use std::ffi::{c_char, c_void, CStr, CString};
use std::path::{Path, PathBuf};
use std::sync::{mpsc, OnceLock};
use std::time::Duration;

const HOST: &str = "https://retroachievements.org";

/// Cliente HTTP único, com tempo limite: sem isso uma rede travada deixaria
/// requisições (e threads) penduradas para sempre.
fn agent() -> &'static ureq::Agent {
    static AGENT: OnceLock<ureq::Agent> = OnceLock::new();
    AGENT.get_or_init(|| {
        ureq::AgentBuilder::new()
            .timeout_connect(Duration::from_secs(10))
            .timeout_read(Duration::from_secs(30))
            .build()
    })
}

// ---------------------------------------------------------------------------
// Conta
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Account {
    pub username: String,
    pub token: String,
    #[serde(default)]
    pub score: u32,
}

impl Account {
    pub fn path(data: &Path) -> PathBuf {
        data.join("retroachievements.json")
    }

    pub fn load(data: &Path) -> Option<Self> {
        serde_json::from_slice(&std::fs::read(Self::path(data)).ok()?).ok()
    }

    /// Grava só para o usuário ler (0600 no Linux e no macOS). O arquivo já
    /// nasce com 0600 (o token nunca fica legível nem por um instante) e é
    /// trocado de uma vez com rename, então uma queda no meio não o corrompe.
    pub fn save(&self, data: &Path) -> std::io::Result<()> {
        use std::io::Write;
        std::fs::create_dir_all(data)?;
        let p = Self::path(data);
        let tmp = p.with_extension("json.tmp");
        // um temporário velho pode ter outras permissões: o modo só vale na criação
        let _ = std::fs::remove_file(&tmp);
        let mut opts = std::fs::OpenOptions::new();
        opts.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            opts.mode(0o600);
        }
        let mut f = opts.open(&tmp)?;
        f.write_all(&serde_json::to_vec_pretty(self).expect("serializa"))?;
        f.sync_all()?;
        drop(f);
        std::fs::rename(&tmp, &p)
    }

    pub fn remove(data: &Path) {
        let _ = std::fs::remove_file(Self::path(data));
    }
}

/// User-Agent no formato pedido pelo RetroAchievements:
/// `Arkan/0.1.0 (Linux 6.8) bsnes_libretro/115 rcheevos/12.5`.
pub fn user_agent(core: Option<(&str, &str)>) -> String {
    let os = match std::env::consts::OS {
        "macos" => "macOS",
        "linux" => "Linux",
        "windows" => "Windows",
        o => o,
    };
    let mut ua = format!("Arkan/{} ({os})", env!("CARGO_PKG_VERSION"));
    if let Some((name, version)) = core {
        let name = name.to_lowercase().replace([' ', '/'], "-");
        let first = version.split_whitespace().next().unwrap_or("").trim_start_matches('v');
        let version: String = first.chars().take_while(|c| c.is_ascii_digit() || *c == '.').collect();
        ua += &format!(" {name}_libretro/{}", if version.is_empty() { "0" } else { &version });
    }
    ua
}

/// Faz login com usuário e senha e devolve o token (a senha não é guardada).
pub fn login_with_password(username: &str, password: &str) -> Result<Account, String> {
    #[derive(Deserialize)]
    #[serde(rename_all = "PascalCase")]
    struct Resp {
        success: bool,
        user: Option<String>,
        token: Option<String>,
        score: Option<u32>,
        softcore_score: Option<u32>,
        error: Option<String>,
    }
    let resp = agent()
        .post(&format!("{HOST}/dorequest.php"))
        .set("User-Agent", &user_agent(None))
        .send_form(&[("r", "login2"), ("u", username), ("p", password)]);
    let body = match resp {
        Ok(r) => r.into_string().map_err(|e| e.to_string())?,
        // o servidor responde 401 com JSON explicando o erro
        Err(ureq::Error::Status(_, r)) => r.into_string().map_err(|e| e.to_string())?,
        Err(e) => return Err(format!("sem conexão com o RetroAchievements: {e}")),
    };
    let r: Resp = serde_json::from_str(&body).map_err(|_| "resposta inesperada do RetroAchievements".to_string())?;
    match (r.success, r.user, r.token) {
        (true, Some(user), Some(token)) => Ok(Account {
            username: user,
            token,
            score: r.softcore_score.unwrap_or(0) + r.score.unwrap_or(0),
        }),
        _ => Err(match r.error {
            Some(e) if e.contains("Invalid user/password") => "Usuário ou senha incorretos.".into(),
            Some(e) => e,
            None => "Usuário ou senha incorretos.".into(),
        }),
    }
}


// ---------------------------------------------------------------------------
// Console e memória
// ---------------------------------------------------------------------------

/// Consoles com conquistas no Arkan.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Console {
    Snes,
    Ps1,
    N64,
    Gba,
    Ps2,
    Psp,
}

impl Console {
    /// Id do console no RetroAchievements.
    pub fn id(self) -> u32 {
        match self {
            Console::Snes => ffi::RC_CONSOLE_SUPER_NINTENDO,
            Console::Ps1 => ffi::RC_CONSOLE_PLAYSTATION,
            Console::N64 => ffi::RC_CONSOLE_NINTENDO_64,
            Console::Gba => ffi::RC_CONSOLE_GAMEBOY_ADVANCE,
            Console::Ps2 => ffi::RC_CONSOLE_PLAYSTATION_2,
            Console::Psp => ffi::RC_CONSOLE_PSP,
        }
    }

    /// Descobre o console pela extensão do arquivo; nos formatos de disco
    /// comuns a PS1, PS2 e PSP (.cue, .bin, .chd, .iso, .cso, .pbp) decide pelo nome do core.
    pub fn detect(path: &Path, core_name: &str) -> Option<Self> {
        let ext = path.extension()?.to_string_lossy().to_lowercase();
        let core = core_name.to_lowercase();
        let ps2_core = core.contains("ps2") || core.contains("pcsx2");
        if core.contains("ppsspp") {
            return matches!(ext.as_str(), "iso" | "cso" | "chd" | "pbp").then_some(Console::Psp);
        }
        Some(match ext.as_str() {
            "sfc" | "smc" => Console::Snes,
            "gba" => Console::Gba,
            "z64" | "n64" | "v64" => Console::N64,
            "iso" | "cso" => Console::Ps2,
            "pbp" => Console::Ps1,
            "cue" | "bin" | "chd" if ps2_core => Console::Ps2,
            "cue" | "bin" | "chd" => Console::Ps1,
            _ => return None,
        })
    }
}

/// Ids de memória do libretro (`retro_get_memory_data`).
pub const MEMORY_SAVE_RAM: u32 = 0;
pub const MEMORY_SYSTEM_RAM: u32 = 2;
pub const MEMORY_VIDEO_RAM: u32 = 3;

/// Um bloco de memória exposto pelo core.
#[derive(Clone, Copy, Debug)]
pub struct Region {
    pub ptr: *mut u8,
    pub len: usize,
}

/// Cópia de `retro_memory_descriptor` (mapa de memória do core).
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

/// O que o core expõe da memória: blocos por id do libretro
/// ([`MEMORY_SYSTEM_RAM`], [`MEMORY_SAVE_RAM`]…) e o mapa de memória, se houver.
/// Os ponteiros precisam valer enquanto a [`Session`] existir.
#[derive(Clone, Debug, Default)]
pub struct Memory {
    pub regions: Vec<(u32, Region)>,
    pub maps: Vec<MemoryDescriptor>,
}

thread_local! {
    // O callback do rc_libretro não tem userdata: a memória em uso fica aqui
    // só durante o rc_libretro_memory_init (que é síncrono).
    static CORE_MEMORY: std::cell::Cell<*const Memory> = const { std::cell::Cell::new(std::ptr::null()) };
}

unsafe extern "C" fn core_memory_info(id: u32, info: *mut ffi::rc_libretro_core_memory_info_t) {
    let mem = CORE_MEMORY.with(|c| c.get());
    let r = mem.as_ref().and_then(|m| m.regions.iter().find(|(i, _)| *i == id)).map(|(_, r)| *r);
    let (data, size) = match r {
        Some(r) if !r.ptr.is_null() => (r.ptr, r.len),
        _ => (std::ptr::null_mut(), 0),
    };
    (*info).data = data;
    (*info).size = size;
}

/// Monta o espaço de endereços do RetroAchievements para o console com o
/// `rc_libretro.c` (usa o mapa de memória se o core tiver; senão os blocos).
/// `None` se nenhuma parte da memória pôde ser mapeada.
fn map_memory(console: Console, memory: &Memory) -> Option<ffi::rc_libretro_memory_regions_t> {
    // as strings só precisam viver durante a montagem: o rc_libretro guarda ponteiros da memória, não do mapa
    let spaces: Vec<Option<CString>> =
        memory.maps.iter().map(|d| d.addrspace.as_deref().and_then(|s| CString::new(s).ok())).collect();
    let descs: Vec<ffi::retro_memory_descriptor> = memory
        .maps
        .iter()
        .zip(&spaces)
        .map(|(d, s)| ffi::retro_memory_descriptor {
            flags: d.flags,
            ptr: d.ptr as *mut c_void,
            offset: d.offset,
            start: d.start,
            select: d.select,
            disconnect: d.disconnect,
            len: d.len,
            addrspace: s.as_ref().map_or(std::ptr::null(), |s| s.as_ptr()),
        })
        .collect();
    let mmap = ffi::retro_memory_map { descriptors: descs.as_ptr(), num_descriptors: descs.len() as std::ffi::c_uint };
    let mut regions: ffi::rc_libretro_memory_regions_t = unsafe { std::mem::zeroed() };
    CORE_MEMORY.with(|c| c.set(memory));
    let ok = unsafe { ffi::rc_libretro_memory_init(&mut regions, &mmap, Some(core_memory_info), console.id()) };
    CORE_MEMORY.with(|c| c.set(std::ptr::null()));
    (ok != 0).then_some(regions)
}

unsafe extern "C" fn on_hash_error(message: *const c_char, _iterator: *const c_void) {
    eprintln!("rcheevos (hash): {}", cstr(message));
}

/// Hash do RetroAchievements do arquivo (lê só o necessário: nos discos, o
/// executável de boot). Pode demorar: chamar fora da thread do jogo.
pub fn hash_file(console: Console, path: &Path) -> Result<String, String> {
    let p = path.to_str().and_then(|s| CString::new(s).ok()).ok_or("caminho inválido")?;
    let mut hash = [0 as c_char; 33];
    let ok = unsafe { ffi::arkan_rc_hash(hash.as_mut_ptr(), console.id(), p.as_ptr(), Some(on_hash_error)) };
    if ok == 0 {
        return Err("não consegui identificar o jogo".into());
    }
    Ok(cstr(hash.as_ptr()))
}

/// Formatos que o leitor de disco da rcheevos não abre (precisariam de um
/// leitor próprio). Melhor avisar do que mandar um hash errado. O .pbp do PSP serve: a
/// rcheevos usa o arquivo inteiro como hash.
fn unsupported_format(console: Console, path: &Path) -> Option<String> {
    let ext = path.extension()?.to_string_lossy().to_lowercase();
    match ext.as_str() {
        "pbp" if console == Console::Psp => None,
        "chd" | "cso" | "pbp" => Some(ext),
        _ => None,
    }
}

// ---------------------------------------------------------------------------
// Sessão durante o jogo
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq)]
pub enum Event {
    /// Jogo reconhecido: conquistas desbloqueadas / total.
    GameLoaded { title: String, unlocked: u32, total: u32 },
    /// O jogo não tem conquistas no RetroAchievements (ou a versão não é reconhecida).
    NoAchievements,
    Unlocked { title: String, description: String, points: u32 },
    Completed { title: String },
    /// Erro de login, de rede ou do servidor, já explicado em português.
    Error(String),
    /// Aviso que não é erro (ex.: jogando sem internet), já em português.
    Notice(String),
}

struct Job {
    url: String,
    post: Option<String>,
    content_type: String,
    callback: ffi::rc_client_server_callback_t,
    data: usize,
}

struct Reply {
    body: Vec<u8>,
    status: i32,
    callback: ffi::rc_client_server_callback_t,
    data: usize,
}

/// O que a thread de rede devolve para a thread do jogo.
enum Msg {
    Reply(Reply),
    Notice(String),
}

/// Estado acessado pelos callbacks da rcheevos, sempre na thread do jogo.
struct Inner {
    user_agent: String,
    /// Espaço de endereços do console, montado pelo rc_libretro.
    regions: ffi::rc_libretro_memory_regions_t,
    /// Fila para a thread de rede da sessão.
    jobs: Option<mpsc::Sender<Job>>,
    events: Vec<Event>,
    logged_in: bool,
}

// ---------------------------------------------------------------------------
// Progresso por jogo (lido pelo hub)
// ---------------------------------------------------------------------------

/// Retrato das conquistas de um jogo, gravado pelo runtime em
/// `<dados>/cheevos/<nome do arquivo>.json` ao abrir o jogo e a cada conquista.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
pub struct GameProgress {
    pub game_id: u32,
    pub title: String,
    pub image: String,
    pub achievements: Vec<AchievementInfo>,
    /// Pontos da conta (casual) no momento do retrato.
    #[serde(default)]
    pub score: u32,
    /// Segundos desde 1970 em que o retrato foi feito.
    #[serde(default)]
    pub updated: u64,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
pub struct AchievementInfo {
    pub id: u32,
    pub title: String,
    pub description: String,
    pub points: u32,
    pub badge: String,
    pub badge_locked: String,
    /// Segundos desde 1970; 0 se ainda está bloqueada.
    pub unlocked: i64,
    /// Ex.: "3/10", quando a conquista mede progresso.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub progress: String,
    /// Porcentagem de jogadores que a têm (0 se o servidor não informou).
    #[serde(default)]
    pub rarity: f32,
}

impl GameProgress {
    pub fn dir(data: &Path) -> PathBuf {
        data.join("cheevos")
    }

    pub fn unlocked(&self) -> usize {
        self.achievements.iter().filter(|a| a.unlocked > 0).count()
    }

    pub fn points_unlocked(&self) -> u32 {
        self.achievements.iter().filter(|a| a.unlocked > 0).map(|a| a.points).sum()
    }

    pub fn points_total(&self) -> u32 {
        self.achievements.iter().map(|a| a.points).sum()
    }

    /// Grava de forma atômica (temporário + rename).
    pub fn save(&self, data: &Path, stem: &str) -> std::io::Result<()> {
        let dir = Self::dir(data);
        std::fs::create_dir_all(&dir)?;
        let p = dir.join(format!("{stem}.json"));
        let tmp = dir.join(format!("{stem}.json.tmp"));
        std::fs::write(&tmp, serde_json::to_vec_pretty(self).expect("serializa"))?;
        std::fs::rename(&tmp, &p)
    }

    pub fn load(data: &Path, stem: &str) -> Option<Self> {
        serde_json::from_slice(&std::fs::read(Self::dir(data).join(format!("{stem}.json"))).ok()?).ok()
    }

    /// Todos os retratos gravados, com o nome do arquivo do jogo.
    pub fn load_all(data: &Path) -> Vec<(String, Self)> {
        let Ok(rd) = std::fs::read_dir(Self::dir(data)) else { return Vec::new() };
        rd.flatten()
            .filter_map(|e| {
                let p = e.path();
                if p.extension()? != "json" {
                    return None;
                }
                let stem = p.file_stem()?.to_string_lossy().into_owned();
                let g = serde_json::from_slice(&std::fs::read(&p).ok()?).ok()?;
                Some((stem, g))
            })
            .collect()
    }
}

/// `RC_CLIENT_ACHIEVEMENT_WARNING_ID` (rc_client.c): daqui para cima são avisos, não conquistas.
const ACHIEVEMENT_WARNING_ID: u32 = 101_000_001;

fn media(url: &str, fallback: impl FnOnce() -> String) -> String {
    if url.is_empty() { fallback() } else { url.to_string() }
}

pub struct Session {
    client: *mut ffi::rc_client_t,
    inner: Box<Inner>,
    replies: mpsc::Receiver<Msg>,
    /// Hash sendo calculado em outra thread; depois, pronto à espera do login.
    hashing: Option<mpsc::Receiver<Result<String, String>>>,
    hash: Option<CString>,
}

fn cstr(p: *const c_char) -> String {
    if p.is_null() {
        String::new()
    } else {
        unsafe { CStr::from_ptr(p) }.to_string_lossy().into_owned()
    }
}

unsafe fn inner<'a>(client: *const ffi::rc_client_t) -> Option<&'a mut Inner> {
    (ffi::rc_client_get_userdata(client) as *mut Inner).as_mut()
}

fn push(client: *const ffi::rc_client_t, e: Event) {
    if let Some(me) = unsafe { inner(client) } {
        me.events.push(e);
    }
}

unsafe extern "C" fn read_memory(address: u32, buffer: *mut u8, num_bytes: u32, client: *mut ffi::rc_client_t) -> u32 {
    match inner(client) {
        Some(me) => ffi::rc_libretro_memory_read(&me.regions, address, buffer, num_bytes),
        None => 0,
    }
}

unsafe extern "C" fn server_call(
    request: *const ffi::rc_api_request_t,
    callback: ffi::rc_client_server_callback_t,
    callback_data: *mut c_void,
    client: *mut ffi::rc_client_t,
) {
    let job = Job {
        url: cstr((*request).url),
        post: (!(*request).post_data.is_null()).then(|| cstr((*request).post_data)),
        content_type: cstr((*request).content_type),
        callback,
        data: callback_data as usize,
    };
    let sent = inner(client).and_then(|me| me.jobs.as_ref()).is_some_and(|tx| tx.send(job).is_ok());
    if !sent {
        // sem thread de rede: responde como erro de rede para a rcheevos não ficar esperando
        let resp = ffi::rc_api_server_response_t {
            body: std::ptr::null(),
            body_length: 0,
            http_status_code: ffi::RC_API_SERVER_RESPONSE_RETRYABLE_CLIENT_ERROR,
        };
        if let Some(cb) = callback {
            cb(&resp, callback_data);
        }
    }
}

/// Uma thread de rede por sessão, atendendo em ordem: a rcheevos faz poucas
/// requisições, e assim nunca há threads sem limite. Sem internet, responde com
/// as cópias guardadas e guarda as conquistas para depois (veja [`offline`]).
struct Net {
    user_agent: String,
    data: PathBuf,
    account: Account,
    /// Jogo da sessão (do `startsession`), para marcar as conquistas na cópia guardada.
    game: u32,
    hash: String,
    /// Depois de uma falha de rede, evita esperar o tempo limite de novo em cada
    /// requisição; o ping (a cada 2 minutos) continua testando a conexão.
    offline_until: Option<std::time::Instant>,
    told_offline: bool,
    out: mpsc::Sender<Msg>,
}

impl Net {
    fn send(&self, job: &Job) -> (i32, String) {
        if offline::simulated() {
            return (ffi::RC_API_SERVER_RESPONSE_RETRYABLE_CLIENT_ERROR, String::new());
        }
        let req = agent().request(if job.post.is_some() { "POST" } else { "GET" }, &job.url).set("User-Agent", &self.user_agent);
        let res = match &job.post {
            Some(body) => req
                .set(
                    "Content-Type",
                    if job.content_type.is_empty() { "application/x-www-form-urlencoded" } else { &job.content_type },
                )
                .send_string(body),
            None => req.call(),
        };
        match res {
            Ok(r) => (r.status() as i32, r.into_string().unwrap_or_default()),
            Err(ureq::Error::Status(code, r)) => (code as i32, r.into_string().unwrap_or_default()),
            Err(_) => (ffi::RC_API_SERVER_RESPONSE_RETRYABLE_CLIENT_ERROR, String::new()),
        }
    }

    fn notice(&mut self) {
        if !self.told_offline {
            self.told_offline = true;
            let _ = self.out.send(Msg::Notice(
                "RetroAchievements sem internet: as conquistas ficam guardadas e são enviadas quando a conexão voltar".into(),
            ));
        }
    }

    /// Atende uma requisição; devolve (status, corpo) para a rcheevos.
    fn handle(&mut self, job: &Job) -> (i32, String) {
        let p = offline::params(&job.url, job.post.as_deref());
        let r = p.get("r").map(String::as_str).unwrap_or("");
        let skip = r != "ping" && self.offline_until.is_some_and(|t| std::time::Instant::now() < t);
        let (mut status, mut body) = if skip { (ffi::RC_API_SERVER_RESPONSE_RETRYABLE_CLIENT_ERROR, String::new()) } else { self.send(job) };
        let offline = !(0..500).contains(&status);
        if !offline {
            self.offline_until = None;
        } else if !skip {
            self.offline_until = Some(std::time::Instant::now() + Duration::from_secs(60));
        }
        match r {
            "login2" if offline => {
                body = offline::login_body(&self.account);
                status = 200;
                self.notice();
            }
            "achievementsets" | "startsession" => {
                if r == "startsession" {
                    self.game = p.get("g").and_then(|g| g.parse().ok()).unwrap_or(0);
                    if let Some(m) = p.get("m") {
                        self.hash = m.clone();
                    }
                }
                if let Some(key) = offline::cache_key(&p) {
                    if !offline && status == 200 && offline::succeeded(&body) {
                        offline::cache_store(&self.data, &key, &body);
                    } else if offline {
                        match offline::cache_load(&self.data, &key) {
                            Some(c) => {
                                body = if r == "startsession" { offline::session_now(&c) } else { c };
                                status = 200;
                                self.notice();
                            }
                            None => {
                                body = serde_json::json!({"Success": false, "Error": "sem internet, e este jogo ainda não foi aberto com conexão. As conquistas dele ficam desligadas desta vez"}).to_string();
                                status = 200;
                            }
                        }
                    }
                }
            }
            "awardachievement" => {
                let a: u32 = p.get("a").and_then(|a| a.parse().ok()).unwrap_or(0);
                let hardcore = p.get("h").is_some_and(|h| h == "1");
                let when = offline::now().saturating_sub(p.get("o").and_then(|o| o.parse().ok()).unwrap_or(0));
                if offline && a != 0 {
                    let pending = Pending {
                        user: self.account.username.clone(),
                        achievement: a,
                        hardcore,
                        hash: p.get("m").cloned().unwrap_or_else(|| self.hash.clone()),
                        game: self.game,
                        when,
                    };
                    match offline::queue(&self.data, pending) {
                        Ok(()) => {
                            body = offline::award_body(a, self.account.score);
                            status = 200;
                            self.notice();
                        }
                        // sem onde guardar: deixa a rcheevos tentar de novo enquanto o jogo estiver aberto
                        Err(e) => eprintln!("RetroAchievements: não deu para guardar a conquista: {e}"),
                    }
                }
                if status == 200 {
                    offline::mark_unlocked(&self.data, self.game, a, hardcore, when);
                }
            }
            _ => {}
        }
        (status, body)
    }

    /// Com a conexão de volta, envia o que ficou guardado.
    fn flush(&mut self) {
        if self.offline_until.is_some() || offline::load_pending(&self.data).is_empty() {
            return;
        }
        let f = flush_pending(&self.data, &self.account, &self.user_agent);
        if f.sent > 0 {
            let n = f.sent;
            let _ = self.out.send(Msg::Notice(format!(
                "RetroAchievements: {n} {} sem internet {} enviada{}",
                if n == 1 { "conquista feita" } else { "conquistas feitas" },
                if n == 1 { "foi" } else { "foram" },
                if n == 1 { "" } else { "s" },
            )));
        }
        self.told_offline = false;
    }
}

fn network_worker(mut net: Net, jobs: mpsc::Receiver<Job>) {
    for job in jobs {
        let (status, body) = net.handle(&job);
        let ok = status == 200;
        if net.out.send(Msg::Reply(Reply { body: body.into_bytes(), status, callback: job.callback, data: job.data })).is_err() {
            break; // a sessão acabou
        }
        if ok {
            net.flush();
        }
    }
}

unsafe extern "C" fn on_event(event: *const ffi::rc_client_event_t, client: *mut ffi::rc_client_t) {
    let e = &*event;
    match e.type_ {
        ffi::RC_CLIENT_EVENT_ACHIEVEMENT_TRIGGERED if !e.achievement.is_null() && (*e.achievement).id >= ACHIEVEMENT_WARNING_ID => {
            // avisos do servidor disparam como conquista: só o de versão interessa ao jogador
            if cstr((*e.achievement).title).contains("Unsupported Game Version") {
                push(client, Event::Error("RetroAchievements: esta versão do jogo não é a que as conquistas suportam".into()));
            }
        }
        ffi::RC_CLIENT_EVENT_ACHIEVEMENT_TRIGGERED if !e.achievement.is_null() => {
            let a = &*e.achievement;
            push(client, Event::Unlocked { title: cstr(a.title), description: cstr(a.description), points: a.points });
        }
        ffi::RC_CLIENT_EVENT_GAME_COMPLETED => {
            let g = ffi::rc_client_get_game_info(client);
            let title = if g.is_null() { String::new() } else { cstr((*g).title) };
            push(client, Event::Completed { title });
        }
        ffi::RC_CLIENT_EVENT_SERVER_ERROR if !e.server_error.is_null() => {
            push(client, Event::Error(format!("RetroAchievements: {}", cstr((*e.server_error).error_message))));
        }
        ffi::RC_CLIENT_EVENT_DISCONNECTED => push(client, Event::Error("RetroAchievements: sem conexão, a conquista será enviada depois".into())),
        _ => {}
    }
}

unsafe extern "C" fn on_log(message: *const c_char, _client: *const ffi::rc_client_t) {
    eprintln!("rcheevos: {}", cstr(message));
}

unsafe extern "C" fn on_game_loaded(result: i32, error: *const c_char, client: *mut ffi::rc_client_t, _ud: *mut c_void) {
    if result == ffi::RC_OK {
        let g = ffi::rc_client_get_game_info(client);
        let mut s = ffi::rc_client_user_game_summary_t::default();
        ffi::rc_client_get_user_game_summary(client, &mut s);
        let title = if g.is_null() { String::new() } else { cstr((*g).title) };
        if s.num_core_achievements == 0 {
            push(client, Event::NoAchievements);
        } else {
            push(client, Event::GameLoaded { title, unlocked: s.num_unlocked_achievements, total: s.num_core_achievements });
        }
    } else if result == ffi::RC_NO_GAME_LOADED || result == ffi::RC_NOT_FOUND {
        push(client, Event::NoAchievements);
    } else {
        push(client, Event::Error(format!("RetroAchievements: {}", cstr(error))));
    }
}

unsafe extern "C" fn on_login(result: i32, error: *const c_char, client: *mut ffi::rc_client_t, _ud: *mut c_void) {
    if result == ffi::RC_OK {
        // o jogo é carregado no próximo pump, quando o hash também estiver pronto
        if let Some(me) = inner(client) {
            me.logged_in = true;
        }
        return;
    }
    let msg = match result {
        ffi::RC_INVALID_CREDENTIALS | ffi::RC_EXPIRED_TOKEN => "RetroAchievements: entre na conta de novo nos Ajustes do Arkan".into(),
        _ => format!("RetroAchievements: {}", cstr(error)),
    };
    push(client, Event::Error(msg));
}

impl Session {
    /// Começa a sessão: login com o token e, em paralelo, o hash do jogo.
    /// `core` é (nome, versão) do core, para o User-Agent; `memory` é lida
    /// agora e seus ponteiros precisam valer enquanto a sessão existir.
    /// `data` é a pasta de dados do Arkan (cópias para jogar sem internet).
    /// O erro já vem explicado em português, pronto para mostrar.
    pub fn start(
        account: &Account,
        data: &Path,
        rom_path: &Path,
        console: Console,
        core: (&str, &str),
        memory: &Memory,
    ) -> Result<Self, String> {
        if let Some(ext) = unsupported_format(console, rom_path) {
            return Err(format!("RetroAchievements: conquistas ainda não funcionam com .{ext}"));
        }
        // tudo que pode falhar vem antes de criar o cliente C, para não vazá-lo
        let user = CString::new(account.username.as_str()).map_err(|_| "RetroAchievements: conta inválida")?;
        let token = CString::new(account.token.as_str()).map_err(|_| "RetroAchievements: conta inválida")?;
        let path = rom_path.to_path_buf();
        if path.to_str().is_none() {
            return Err("RetroAchievements: o caminho do jogo tem caracteres inválidos".into());
        }
        let regions = map_memory(console, memory)
            .ok_or("RetroAchievements: o core não expõe a memória do jogo, conquistas desligadas")?;

        // o hash lê o arquivo (no N64, a ROM inteira): fica fora da thread do jogo
        let (hash_tx, hashing) = mpsc::channel();
        std::thread::Builder::new()
            .name("rcheevos-hash".into())
            .spawn(move || {
                let _ = hash_tx.send(hash_file(console, &path));
            })
            .map_err(|e| format!("RetroAchievements: {e}"))?;

        let (jobs_tx, jobs) = mpsc::channel();
        let (replies_tx, replies) = mpsc::channel();
        let mut inner = Box::new(Inner { user_agent: String::new(), regions, jobs: Some(jobs_tx), events: Vec::new(), logged_in: false });
        unsafe {
            let client = ffi::rc_client_create(Some(read_memory), Some(server_call));
            if client.is_null() {
                return Err("RetroAchievements: não foi possível iniciar".into());
            }
            ffi::rc_client_set_userdata(client, &mut *inner as *mut Inner as *mut c_void);
            let mut clause = [0 as c_char; 64];
            ffi::rc_client_get_user_agent_clause(client, clause.as_mut_ptr(), clause.len());
            inner.user_agent = format!("{} {}", user_agent(Some(core)), cstr(clause.as_ptr()));
            let net = Net {
                user_agent: inner.user_agent.clone(),
                data: data.to_path_buf(),
                account: account.clone(),
                game: 0,
                hash: String::new(),
                offline_until: None,
                told_offline: false,
                out: replies_tx,
            };
            // a partir daqui a sessão é dona do cliente: qualquer saída passa pelo Drop
            let session = Self { client, inner, replies, hashing: Some(hashing), hash: None };
            if let Err(e) = std::thread::Builder::new().name("rcheevos-net".into()).spawn(move || network_worker(net, jobs)) {
                return Err(format!("RetroAchievements: {e}"));
            }
            ffi::rc_client_enable_logging(client, ffi::RC_CLIENT_LOG_LEVEL_WARN, Some(on_log));
            ffi::rc_client_set_event_handler(client, Some(on_event));
            ffi::rc_client_set_hardcore_enabled(client, 0);
            // a rcheevos copia usuário e token para a requisição antes de voltar
            ffi::rc_client_begin_login_with_token(client, user.as_ptr(), token.as_ptr(), Some(on_login), std::ptr::null_mut());
            eprintln!("RetroAchievements: {} · {:?} · {}", account.username, console, session.inner.user_agent);
            Ok(session)
        }
    }

    /// Entrega as respostas HTTP e o hash prontos e devolve os eventos novos.
    pub fn pump(&mut self) -> Vec<Event> {
        while let Ok(m) = self.replies.try_recv() {
            let r = match m {
                Msg::Reply(r) => r,
                Msg::Notice(n) => {
                    self.inner.events.push(Event::Notice(n));
                    continue;
                }
            };
            let resp = ffi::rc_api_server_response_t {
                body: r.body.as_ptr() as *const c_char,
                body_length: r.body.len(),
                http_status_code: r.status,
            };
            // `r.body` vive até o fim desta iteração; a rcheevos lê a resposta durante o callback
            if let Some(cb) = r.callback {
                unsafe { cb(&resp, r.data as *mut c_void) };
            }
        }
        if let Some(rx) = &self.hashing {
            let done = match rx.try_recv() {
                Ok(Ok(h)) => {
                    self.hash = CString::new(h).ok();
                    true
                }
                Ok(Err(e)) => {
                    self.inner.events.push(Event::Error(format!("RetroAchievements: {e}")));
                    true
                }
                Err(mpsc::TryRecvError::Empty) => false,
                Err(mpsc::TryRecvError::Disconnected) => true,
            };
            if done {
                self.hashing = None;
            }
        }
        if self.inner.logged_in {
            if let Some(hash) = self.hash.take() {
                // a rcheevos copia o hash; o CString pode morrer depois da chamada
                unsafe { ffi::rc_client_begin_load_game(self.client, hash.as_ptr(), Some(on_game_loaded), std::ptr::null_mut()) };
            }
        }
        std::mem::take(&mut self.inner.events)
    }

    /// Chamar depois de cada frame emulado.
    pub fn frame(&mut self) {
        unsafe { ffi::rc_client_do_frame(self.client) }
    }

    /// Chamar periodicamente com o jogo pausado.
    pub fn idle(&mut self) {
        unsafe { ffi::rc_client_idle(self.client) }
    }

    /// Retrato das conquistas do jogo carregado (`None` antes de carregar ou sem conquistas).
    pub fn progress(&self) -> Option<GameProgress> {
        unsafe {
            let g = ffi::rc_client_get_game_info(self.client);
            if g.is_null() || (*g).id == 0 {
                return None;
            }
            let g = &*g;
            let badge = cstr(g.badge_name);
            let mut out = GameProgress {
                game_id: g.id,
                title: cstr(g.title),
                image: media(&cstr(g.badge_url), || {
                    if badge.is_empty() { String::new() } else { format!("https://media.retroachievements.org/Images/{badge}.png") }
                }),
                ..Default::default()
            };
            let user = ffi::rc_client_get_user_info(self.client);
            if !user.is_null() {
                out.score = (*user).score_softcore.max((*user).score);
            }
            let list = ffi::rc_client_create_achievement_list(
                self.client,
                ffi::RC_CLIENT_ACHIEVEMENT_CATEGORY_CORE,
                ffi::RC_CLIENT_ACHIEVEMENT_LIST_GROUPING_LOCK_STATE,
            );
            if list.is_null() {
                return None;
            }
            let l = &*list;
            for b in 0..l.num_buckets as usize {
                let bucket = &*l.buckets.add(b);
                for i in 0..bucket.num_achievements as usize {
                    let a = &**bucket.achievements.add(i);
                    // avisos do servidor (ex.: "Unknown Emulator") vêm como conquistas falsas
                    if a.id >= ACHIEVEMENT_WARNING_ID {
                        continue;
                    }
                    let name = CStr::from_ptr(a.badge_name.as_ptr()).to_string_lossy().into_owned();
                    out.achievements.push(AchievementInfo {
                        id: a.id,
                        title: cstr(a.title),
                        description: cstr(a.description),
                        points: a.points,
                        badge: media(&cstr(a.badge_url), || format!("https://media.retroachievements.org/Badge/{name}.png")),
                        badge_locked: media(&cstr(a.badge_locked_url), || {
                            format!("https://media.retroachievements.org/Badge/{name}_lock.png")
                        }),
                        unlocked: if a.unlocked != 0 { a.unlock_time.max(1) } else { 0 },
                        progress: CStr::from_ptr(a.measured_progress.as_ptr()).to_string_lossy().into_owned(),
                        rarity: a.rarity,
                    });
                }
            }
            ffi::rc_client_destroy_achievement_list(list);
            // ordem estável: desbloqueadas mais recentes primeiro, depois as que faltam por id
            out.achievements.sort_by(|x, y| (y.unlocked > 0).cmp(&(x.unlocked > 0)).then(y.unlocked.cmp(&x.unlocked)).then(x.id.cmp(&y.id)));
            out.updated = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
            (!out.achievements.is_empty()).then_some(out)
        }
    }

    pub fn user_agent(&self) -> &str {
        &self.inner.user_agent
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        // o cliente morre antes do Inner (que os callbacks usam); depois, a fila
        // fechada faz a thread de rede terminar após a requisição em curso
        unsafe { ffi::rc_client_destroy(self.client) }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn offline_award_is_queued_and_marked() {
        // só esta parte do processo de teste fica "sem internet"
        unsafe { std::env::set_var("ARKAN_RA_OFFLINE", "1") };
        let data = std::env::temp_dir().join(format!("arkan-net-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&data);
        let (out, rx) = mpsc::channel();
        let account = Account { username: "fulano".into(), token: "tok".into(), score: 10 };
        let mut net = Net { user_agent: "t".into(), data: data.clone(), account, game: 0, hash: String::new(), offline_until: None, told_offline: false, out };
        let job = |post: &str| Job { url: "https://retroachievements.org/dorequest.php".into(), post: Some(post.into()), content_type: String::new(), callback: None, data: 0 };

        // login sem internet: montado da conta
        let (st, body) = net.handle(&job("r=login2&u=fulano&t=tok"));
        assert_eq!(st, 200);
        assert!(body.contains("\"User\":\"fulano\""));
        // jogo nunca aberto com internet: erro explicado
        let (st, body) = net.handle(&job("r=achievementsets&u=fulano&t=tok&m=abc"));
        assert_eq!(st, 200);
        assert!(!offline::succeeded(&body));
        // com a sessão guardada, ela volta com a hora atual
        offline::cache_store(&data, "session-9", r#"{"Success":true,"Unlocks":[],"ServerNow":1}"#);
        let (st, body) = net.handle(&job("r=startsession&u=fulano&t=tok&g=9&h=0&m=abc"));
        assert_eq!(st, 200);
        assert!(offline::succeeded(&body) && !body.contains("\"ServerNow\":1}"));
        // conquista: "sucesso" local, guardada na fila e marcada na sessão
        let (st, body) = net.handle(&job("r=awardachievement&u=fulano&t=tok&a=55&h=0&m=abc&v=x"));
        assert_eq!(st, 200);
        assert!(body.contains("\"AchievementID\":55"));
        let q = load_pending(&data);
        assert_eq!((q.len(), q[0].achievement, q[0].game, q[0].hash.as_str()), (1, 55, 9, "abc"));
        assert!(offline::cache_load(&data, "session-9").unwrap().contains("\"ID\":55"));
        // um aviso só por sessão
        assert_eq!(rx.try_iter().filter(|m| matches!(m, Msg::Notice(_))).count(), 1);
        // sem internet, o envio deixa tudo na fila
        assert_eq!(flush_pending(&data, &net.account, "t"), Flushed { sent: 0, dropped: 0, left: 1 });
        let _ = std::fs::remove_dir_all(&data);
    }

    #[test]
    fn game_progress_roundtrip_and_totals() {
        let dir = std::env::temp_dir().join(format!("arkan-cheevos-{}", std::process::id()));
        let a = |id, points, unlocked| AchievementInfo { id, points, unlocked, title: format!("a{id}"), ..Default::default() };
        let p = GameProgress { game_id: 7, title: "Jogo".into(), achievements: vec![a(1, 5, 100), a(2, 10, 0), a(3, 25, 200)], ..Default::default() };
        p.save(&dir, "Jogo (USA)").unwrap();
        assert_eq!(GameProgress::load(&dir, "Jogo (USA)"), Some(p.clone()));
        assert_eq!((p.unlocked(), p.points_unlocked(), p.points_total()), (2, 30, 40));
        let all = GameProgress::load_all(&dir);
        assert_eq!(all.len(), 1);
        assert_eq!(all[0].0, "Jogo (USA)");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn user_agent_format() {
        let ua = user_agent(Some(("bsnes", "115 (v115)")));
        assert!(ua.starts_with(&format!("Arkan/{} (", env!("CARGO_PKG_VERSION"))));
        assert!(ua.ends_with(") bsnes_libretro/115"), "{ua}");
    }

    #[test]
    fn links_rcheevos() {
        // cria e destrói um cliente: garante que a biblioteca C compilou e linkou
        unsafe {
            let c = ffi::rc_client_create(Some(read_memory), Some(server_call));
            assert!(!c.is_null());
            let mut clause = [0 as c_char; 64];
            ffi::rc_client_get_user_agent_clause(c, clause.as_mut_ptr(), clause.len());
            assert!(cstr(clause.as_ptr()).starts_with("rcheevos/"));
            ffi::rc_client_destroy(c);
        }
    }

    fn scratch(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("arkan-cheevos-test-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        d.join(name)
    }

    #[test]
    fn hashes_snes_and_gba() {
        let rom: Vec<u8> = (0..0x8000u32).map(|i| (i * 7 + 3) as u8).collect();
        let sfc = scratch("jogo.sfc");
        std::fs::write(&sfc, &rom).unwrap();
        let h = hash_file(Console::Snes, &sfc).unwrap();
        assert_eq!(h.len(), 32, "{h}");
        assert!(h.chars().all(|c| c.is_ascii_hexdigit()));
        // .smc com cabeçalho de copiadora (512 bytes) tem o mesmo hash da ROM limpa
        let smc = scratch("jogo.smc");
        std::fs::write(&smc, [vec![0u8; 512], rom.clone()].concat()).unwrap();
        assert_eq!(hash_file(Console::Snes, &smc).unwrap(), h);

        let gba = scratch("jogo.gba");
        std::fs::write(&gba, &rom).unwrap();
        assert_eq!(hash_file(Console::Gba, &gba).unwrap().len(), 32);
        assert!(hash_file(Console::Gba, &scratch("nao-existe.gba")).is_err());
        // EBOOT.PBP do PSP: a rcheevos usa o arquivo inteiro
        let pbp = scratch("EBOOT.PBP");
        std::fs::write(&pbp, b"\0PBP\0\0\x01\0qualquer coisa").unwrap();
        assert_eq!(hash_file(Console::Psp, &pbp).unwrap().len(), 32);
        let _ = std::fs::remove_dir_all(sfc.parent().unwrap());
    }

    #[test]
    fn detects_console() {
        assert_eq!(Console::detect(Path::new("a.SFC"), "bsnes"), Some(Console::Snes));
        assert_eq!(Console::detect(Path::new("a.z64"), "ParaLLEl N64"), Some(Console::N64));
        assert_eq!(Console::detect(Path::new("a.cue"), "SwanStation"), Some(Console::Ps1));
        assert_eq!(Console::detect(Path::new("a.cue"), "LRPS2"), Some(Console::Ps2));
        assert_eq!(Console::detect(Path::new("a.iso"), "pcsx2"), Some(Console::Ps2));
        assert_eq!(Console::detect(Path::new("a.zip"), "bsnes"), None);
        assert_eq!(Console::detect(Path::new("a.iso"), "PPSSPP"), Some(Console::Psp));
        assert_eq!(Console::detect(Path::new("EBOOT.PBP"), "PPSSPP"), Some(Console::Psp));
        assert_eq!(Console::detect(Path::new("a.pbp"), "SwanStation"), Some(Console::Ps1));
        assert_eq!(Console::detect(Path::new("a.elf"), "PPSSPP"), None);
        assert!(unsupported_format(Console::Ps1, Path::new("a.chd")).is_some());
        assert!(unsupported_format(Console::Ps1, Path::new("a.cue")).is_none());
        assert!(unsupported_format(Console::Ps1, Path::new("a.pbp")).is_some());
        assert!(unsupported_format(Console::Psp, Path::new("a.pbp")).is_none());
        assert!(unsupported_format(Console::Psp, Path::new("a.cso")).is_some());
    }

    #[test]
    fn maps_snes_without_memory_map() {
        // sem mapa: a RAM do sistema vai em 0x000000 e a do cartucho em 0x020000
        let mut wram = vec![0u8; 0x20000];
        let mut sram = vec![0u8; 0x2000];
        wram[0x10] = 0xAB;
        sram[0x5] = 0xCD;
        let memory = Memory {
            regions: vec![
                (MEMORY_SYSTEM_RAM, Region { ptr: wram.as_mut_ptr(), len: wram.len() }),
                (MEMORY_SAVE_RAM, Region { ptr: sram.as_mut_ptr(), len: sram.len() }),
            ],
            maps: Vec::new(),
        };
        let r = map_memory(Console::Snes, &memory).unwrap();
        let mut b = [0u8; 1];
        unsafe {
            assert_eq!(ffi::rc_libretro_memory_read(&r, 0x10, b.as_mut_ptr(), 1), 1);
            assert_eq!(b[0], 0xAB);
            assert_eq!(ffi::rc_libretro_memory_read(&r, 0x020005, b.as_mut_ptr(), 1), 1);
            assert_eq!(b[0], 0xCD);
        }
        assert!(map_memory(Console::Snes, &Memory::default()).is_none());
    }

    #[test]
    fn maps_psp_ram_block() {
        // o PPSSPP expõe só a RAM (64 MB, sem mapa): o endereço do RetroAchievements é o
        // deslocamento dentro dela (a RAM do jogo começa em 0x00800000)
        let mut ram = vec![0u8; 64 << 20];
        ram[0x0080_0010] = 0x5A;
        let memory = Memory { regions: vec![(MEMORY_SYSTEM_RAM, Region { ptr: ram.as_mut_ptr(), len: ram.len() })], maps: Vec::new() };
        let r = map_memory(Console::Psp, &memory).unwrap();
        let mut b = [0u8; 1];
        unsafe {
            assert_eq!(ffi::rc_libretro_memory_read(&r, 0x0080_0010, b.as_mut_ptr(), 1), 1);
        }
        assert_eq!(b[0], 0x5A);
    }

    #[test]
    fn maps_gba_with_memory_map() {
        // como o mGBA: IWRAM em 0x03000000 e EWRAM em 0x02000000 no mapa do core
        let mut iwram = vec![0u8; 0x8000];
        let mut ewram = vec![0u8; 0x40000];
        iwram[1] = 0x11;
        ewram[2] = 0x22;
        let desc = |ptr: *mut u8, start, len| MemoryDescriptor {
            flags: 0,
            ptr,
            offset: 0,
            start,
            select: 0,
            disconnect: 0,
            len,
            addrspace: None,
        };
        let memory = Memory {
            regions: Vec::new(),
            maps: vec![desc(iwram.as_mut_ptr(), 0x0300_0000, 0x8000), desc(ewram.as_mut_ptr(), 0x0200_0000, 0x40000)],
        };
        let r = map_memory(Console::Gba, &memory).unwrap();
        let mut b = [0u8; 1];
        unsafe {
            ffi::rc_libretro_memory_read(&r, 0x000001, b.as_mut_ptr(), 1);
            assert_eq!(b[0], 0x11);
            ffi::rc_libretro_memory_read(&r, 0x008002, b.as_mut_ptr(), 1);
            assert_eq!(b[0], 0x22);
        }
    }
}
