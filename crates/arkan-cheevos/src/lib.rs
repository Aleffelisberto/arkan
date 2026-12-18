//! RetroAchievements no Arkan, em modo casual.
//!
//! - [`Account`]: a conta do usuário (nome e token, nunca a senha), gravada em
//!   `<dados>/retroachievements.json`. O hub faz o login com senha uma vez via
//!   [`login_with_password`]; o runtime usa só o token.
//! - [`Session`]: acompanha as conquistas durante o jogo usando o `rc_client`
//!   da rcheevos. As requisições HTTP rodam em threads; as respostas e os
//!   eventos são entregues na thread do jogo em [`Session::pump`].
//!
//! O hardcore fica sempre desligado até o Arkan ser aprovado pelo
//! RetroAchievements (veja docs/decisoes.md).

mod ffi;

use serde::{Deserialize, Serialize};
use std::ffi::{c_char, c_void, CStr, CString};
use std::path::{Path, PathBuf};
use std::sync::{mpsc, Arc, Mutex};

const HOST: &str = "https://retroachievements.org";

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

    /// Grava só para o usuário ler (0600 no Linux e no macOS).
    pub fn save(&self, data: &Path) -> std::io::Result<()> {
        std::fs::create_dir_all(data)?;
        let p = Self::path(data);
        std::fs::write(&p, serde_json::to_vec_pretty(self).expect("serializa"))?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o600))?;
        }
        Ok(())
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
    let resp = ureq::post(&format!("{HOST}/dorequest.php"))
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
}

/// Memória do console exposta pelo core.
#[derive(Clone, Copy)]
pub struct Region {
    pub ptr: *mut u8,
    pub len: usize,
}

struct Reply {
    body: Vec<u8>,
    status: i32,
    callback: ffi::rc_client_server_callback_t,
    data: usize,
}

struct Inner {
    user_agent: String,
    /// RAM do sistema e RAM do cartucho, no mapa de memória do SNES do RetroAchievements.
    wram: Option<Region>,
    sram: Option<Region>,
    replies_tx: mpsc::Sender<Reply>,
    events: Arc<Mutex<Vec<Event>>>,
    rom_path: CString,
    rom: Vec<u8>,
}

pub struct Session {
    client: *mut ffi::rc_client_t,
    inner: Box<Inner>,
    replies: mpsc::Receiver<Reply>,
    events: Arc<Mutex<Vec<Event>>>,
}

fn cstr(p: *const c_char) -> String {
    if p.is_null() {
        String::new()
    } else {
        unsafe { CStr::from_ptr(p) }.to_string_lossy().into_owned()
    }
}

unsafe fn inner<'a>(client: *const ffi::rc_client_t) -> &'a mut Inner {
    &mut *(ffi::rc_client_get_userdata(client) as *mut Inner)
}

fn push(client: *const ffi::rc_client_t, e: Event) {
    unsafe { inner(client) }.events.lock().unwrap().push(e);
}

unsafe extern "C" fn read_memory(address: u32, buffer: *mut u8, num_bytes: u32, client: *mut ffi::rc_client_t) -> u32 {
    let me = inner(client);
    let (region, offset) = match address {
        0x000000..=0x01FFFF => (me.wram, address as usize),
        0x020000..=0x09FFFF => (me.sram, address as usize - 0x020000),
        _ => (None, 0),
    };
    let Some(r) = region else { return 0 };
    if offset >= r.len {
        return 0;
    }
    let n = (num_bytes as usize).min(r.len - offset);
    std::ptr::copy_nonoverlapping(r.ptr.add(offset), buffer, n);
    n as u32
}

unsafe extern "C" fn server_call(
    request: *const ffi::rc_api_request_t,
    callback: ffi::rc_client_server_callback_t,
    callback_data: *mut c_void,
    client: *mut ffi::rc_client_t,
) {
    let me = inner(client);
    let url = cstr((*request).url);
    let post = (!(*request).post_data.is_null()).then(|| cstr((*request).post_data));
    let ctype = cstr((*request).content_type);
    let ua = me.user_agent.clone();
    let tx = me.replies_tx.clone();
    let data = callback_data as usize;
    std::thread::spawn(move || {
        let req = ureq::request(if post.is_some() { "POST" } else { "GET" }, &url).set("User-Agent", &ua);
        let res = match &post {
            Some(body) => req
                .set("Content-Type", if ctype.is_empty() { "application/x-www-form-urlencoded" } else { &ctype })
                .send_string(body),
            None => req.call(),
        };
        let (status, body) = match res {
            Ok(r) => (r.status() as i32, r.into_string().unwrap_or_default()),
            Err(ureq::Error::Status(code, r)) => (code as i32, r.into_string().unwrap_or_default()),
            Err(_) => (ffi::RC_API_SERVER_RESPONSE_RETRYABLE_CLIENT_ERROR, String::new()),
        };
        let _ = tx.send(Reply { body: body.into_bytes(), status, callback, data });
    });
}

unsafe extern "C" fn on_event(event: *const ffi::rc_client_event_t, client: *mut ffi::rc_client_t) {
    let e = &*event;
    match e.type_ {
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
    // a ROM só era necessária para calcular o hash
    inner(client).rom = Vec::new();
}

unsafe extern "C" fn on_login(result: i32, error: *const c_char, client: *mut ffi::rc_client_t, _ud: *mut c_void) {
    if result != ffi::RC_OK {
        let msg = match result {
            ffi::RC_INVALID_CREDENTIALS | ffi::RC_EXPIRED_TOKEN => "RetroAchievements: entre na conta de novo nos Ajustes do Arkan".into(),
            _ => format!("RetroAchievements: {}", cstr(error)),
        };
        push(client, Event::Error(msg));
        return;
    }
    let me = inner(client);
    ffi::rc_client_begin_identify_and_load_game(
        client,
        ffi::RC_CONSOLE_SUPER_NINTENDO,
        me.rom_path.as_ptr(),
        me.rom.as_ptr(),
        me.rom.len(),
        Some(on_game_loaded),
        std::ptr::null_mut(),
    );
}

impl Session {
    /// Começa a sessão: login com o token e identificação do jogo pelo conteúdo.
    /// Só SNES por enquanto. `core` é (nome, versão) do core, para o User-Agent.
    pub fn start(account: &Account, rom_path: &Path, core: (&str, &str), wram: Option<Region>, sram: Option<Region>) -> Option<Self> {
        let rom = std::fs::read(rom_path).ok()?;
        let (replies_tx, replies) = mpsc::channel();
        let events = Arc::new(Mutex::new(Vec::new()));
        let mut inner = Box::new(Inner {
            user_agent: String::new(),
            wram,
            sram,
            replies_tx,
            events: events.clone(),
            rom_path: CString::new(rom_path.to_string_lossy().as_bytes()).ok()?,
            rom,
        });
        unsafe {
            let client = ffi::rc_client_create(Some(read_memory), Some(server_call));
            if client.is_null() {
                return None;
            }
            ffi::rc_client_set_userdata(client, &mut *inner as *mut Inner as *mut c_void);
            let mut clause = [0 as c_char; 64];
            ffi::rc_client_get_user_agent_clause(client, clause.as_mut_ptr(), clause.len());
            inner.user_agent = format!("{} {}", user_agent(Some(core)), cstr(clause.as_ptr()));
            ffi::rc_client_enable_logging(client, ffi::RC_CLIENT_LOG_LEVEL_WARN, Some(on_log));
            ffi::rc_client_set_event_handler(client, Some(on_event));
            ffi::rc_client_set_hardcore_enabled(client, 0);
            let user = CString::new(account.username.as_str()).ok()?;
            let token = CString::new(account.token.as_str()).ok()?;
            ffi::rc_client_begin_login_with_token(client, user.as_ptr(), token.as_ptr(), Some(on_login), std::ptr::null_mut());
            eprintln!("RetroAchievements: {} · {}", account.username, inner.user_agent);
            Some(Self { client, inner, replies, events })
        }
    }

    /// Entrega as respostas HTTP prontas e devolve os eventos novos.
    pub fn pump(&mut self) -> Vec<Event> {
        while let Ok(r) = self.replies.try_recv() {
            let resp = ffi::rc_api_server_response_t {
                body: r.body.as_ptr() as *const c_char,
                body_length: r.body.len(),
                http_status_code: r.status,
            };
            if let Some(cb) = r.callback {
                unsafe { cb(&resp, r.data as *mut c_void) };
            }
        }
        std::mem::take(&mut *self.events.lock().unwrap())
    }

    /// Chamar depois de cada frame emulado.
    pub fn frame(&mut self) {
        unsafe { ffi::rc_client_do_frame(self.client) }
    }

    /// Chamar periodicamente com o jogo pausado.
    pub fn idle(&mut self) {
        unsafe { ffi::rc_client_idle(self.client) }
    }

    pub fn user_agent(&self) -> &str {
        &self.inner.user_agent
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        unsafe { ffi::rc_client_destroy(self.client) }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
}
