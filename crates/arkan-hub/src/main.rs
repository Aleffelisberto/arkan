//! arkan-hub: servidor local do hub.
//!
//! Serve a interface (apps/hub) no navegador, mantém a biblioteca do usuário e
//! abre o `arkan-run` quando um jogo é escolhido. É a ponte até o app Tauri:
//! as mesmas rotas viram comandos do Tauri depois, e a interface não muda.

use anyhow::{bail, Context, Result};
use arkan_library::{Console, Game};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{Arc, Mutex};
use std::time::{Instant, SystemTime, UNIX_EPOCH};
use tiny_http::{Header, Method, Request, Response, Server};

const HELP: &str = "\
arkan-hub: abre o hub do Arkan no navegador

USO:
  arkan-hub [--port 7878] [--no-open] [--ui <pasta>] [--data <pasta>]

  --port <n>      porta local [padrão: 7878]
  --no-open       não abre o navegador sozinho
  --ui <pasta>    interface compilada [padrão: apps/hub/dist]
  --data <pasta>  dados do Arkan (pastas, saves, emuladores) [padrão: pasta de dados do sistema]
";

// ---------------------------------------------------------------------------
// Estado persistido
// ---------------------------------------------------------------------------

#[derive(Default, Serialize, Deserialize)]
struct Config {
    folders: Vec<PathBuf>,
}

#[derive(Default, Clone, Serialize, Deserialize)]
struct Stat {
    /// Último jogo, em segundos desde 1970.
    last: u64,
    /// Tempo total de jogo em segundos.
    seconds: u64,
}

struct Playing {
    id: String,
    title: String,
    started: Instant,
}

struct Hub {
    data: PathBuf,
    config: Config,
    stats: HashMap<String, Stat>,
    games: Vec<Game>,
    playing: Option<Playing>,
    /// Último erro ao abrir um jogo (mostrado na interface).
    last_error: Option<String>,
    /// Jogos que apareceram sozinhos nas pastas: (contador, títulos). A interface avisa
    /// quando o contador muda.
    added: (u64, Vec<String>),
}

fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

impl Hub {
    fn load(data: PathBuf) -> Self {
        let config = read_json(&data.join("config.json")).unwrap_or_default();
        let stats = read_json(&data.join("stats.json")).unwrap_or_default();
        let mut h = Hub { data, config, stats, games: vec![], playing: None, last_error: None, added: (0, vec![]) };
        h.rescan();
        h
    }

    fn rescan(&mut self) {
        self.games = arkan_library::scan(&self.config.folders);
        import_bios(&self.data, &self.config.folders);
    }

    fn save(&self) {
        write_json(&self.data.join("config.json"), &self.config);
        write_json(&self.data.join("stats.json"), &self.stats);
    }

    fn save_stem(g: &Game) -> String {
        let f = g.inner.clone().unwrap_or_else(|| g.path.file_name().unwrap_or_default().to_string_lossy().into_owned());
        let base = Path::new(&f).file_stem().unwrap_or_default().to_string_lossy().into_owned();
        base
    }

    fn state_json(&self) -> serde_json::Value {
        let games: Vec<_> = self
            .games
            .iter()
            .map(|g| {
                let st = self.stats.get(&g.id).cloned().unwrap_or_default();
                let stem = Self::save_stem(g);
                let saves = self.data.join("saves");
                serde_json::json!({
                    "id": g.id,
                    "title": g.title,
                    "name": g.name,
                    "region": g.region,
                    "console": g.console,
                    "file": g.path.file_name().map(|s| s.to_string_lossy().into_owned()),
                    "size": g.size,
                    "thumb": arkan_library::thumbnail_name(&g.name),
                    "system": g.console.thumbnails_system(),
                    "playable": true,
                    "last": st.last,
                    "seconds": st.seconds,
                    "has_save": saves.join(format!("{stem}.srm")).exists(),
                    "has_state": saves.join(format!("{stem}.state1")).exists(),
                })
            })
            .collect();
        serde_json::json!({
            "folders": self.config.folders,
            "games": games,
            "playing": self.playing.as_ref().map(|p| serde_json::json!({"id": p.id, "title": p.title, "for": p.started.elapsed().as_secs()})),
            "core_ready": core_path(&self.data, Console::Snes).exists(),
            "cores": {
                "SNES": core_path(&self.data, Console::Snes).exists(),
                "PS1": core_path(&self.data, Console::Ps1).exists(),
                "N64": core_path(&self.data, Console::N64).exists(),
                "GBA": core_path(&self.data, Console::Gba).exists(),
            },
            "ps1_bios": ps1_bios(&self.data),
            "video": arkan_library::Video::load(&self.data),
            "data_dir": self.data,
            "version": env!("CARGO_PKG_VERSION"),
            // só o nome e os pontos: o token nunca sai do servidor local
            "ra": arkan_cheevos::Account::load(&self.data).map(|a| serde_json::json!({"username": a.username, "score": a.score})),
            "error": self.last_error,
            "added": {"seq": self.added.0, "titles": self.added.1},
        })
    }
}

// ---------------------------------------------------------------------------
// Pastas observadas
// ---------------------------------------------------------------------------

/// Assinatura barata das pastas (nome, tamanho e data de cada arquivo, até 4 níveis):
/// muda quando um download termina, um arquivo é renomeado ou apagado.
fn fingerprint(folders: &[PathBuf]) -> u64 {
    use std::hash::{Hash, Hasher};
    fn walk(dir: &Path, depth: u32, h: &mut std::collections::hash_map::DefaultHasher) {
        let Ok(rd) = std::fs::read_dir(dir) else { return };
        let mut entries: Vec<_> = rd.flatten().filter(|e| !e.file_name().to_string_lossy().starts_with('.')).collect();
        entries.sort_by_key(|e| e.file_name());
        for e in entries {
            let Ok(m) = e.metadata() else { continue };
            if m.is_dir() {
                if depth < 4 {
                    walk(&e.path(), depth + 1, h);
                }
                continue;
            }
            e.file_name().hash(h);
            m.len().hash(h);
            m.modified().ok().hash(h);
        }
    }
    let mut h = std::collections::hash_map::DefaultHasher::new();
    for f in folders {
        f.hash(&mut h);
        walk(f, 0, &mut h);
    }
    h.finish()
}

/// Olha as pastas a cada 3 s e reescaneia quando algo muda, avisando dos jogos novos.
/// O scan roda fora do lock: a interface continua respondendo enquanto ele lê os arquivos.
fn watch_folders(hub: Arc<Mutex<Hub>>) {
    let folders = || hub.lock().unwrap().config.folders.clone();
    let mut last = fingerprint(&folders());
    loop {
        std::thread::sleep(std::time::Duration::from_secs(3));
        let dirs = folders();
        let fp = fingerprint(&dirs);
        if fp == last {
            continue;
        }
        last = fp;
        let games = arkan_library::scan(&dirs);
        let data = hub.lock().unwrap().data.clone();
        import_bios(&data, &dirs);
        let mut h = hub.lock().unwrap();
        if h.config.folders != dirs {
            continue; // o usuário mexeu nas pastas no meio do scan; a próxima volta pega
        }
        let new: Vec<String> = games.iter().filter(|g| !h.games.iter().any(|o| o.id == g.id)).map(|g| g.title.clone()).collect();
        h.games = games;
        if !new.is_empty() {
            println!("jogos novos: {}", new.join(", "));
            h.added = (h.added.0 + 1, new);
        }
    }
}

fn read_json<T: for<'a> Deserialize<'a>>(p: &Path) -> Option<T> {
    serde_json::from_slice(&std::fs::read(p).ok()?).ok()
}

fn write_json<T: Serialize>(p: &Path, v: &T) {
    if let Some(d) = p.parent() {
        let _ = std::fs::create_dir_all(d);
    }
    if let Ok(s) = serde_json::to_vec_pretty(v) {
        let _ = std::fs::write(p, s);
    }
}

// ---------------------------------------------------------------------------
// Emulador (core) e runtime
// ---------------------------------------------------------------------------

/// Emulador (core libretro) de cada console: bsnes no SNES, SwanStation no PS1,
/// ParaLLEl N64 (com o RDP angrylion, em software) no N64 e mGBA no GBA.
fn core_name(c: Console) -> &'static str {
    match c {
        Console::Snes => "bsnes",
        Console::Ps1 => "swanstation",
        Console::N64 => "parallel_n64",
        Console::Gba => "mgba",
    }
}

fn core_file(c: Console) -> String {
    let ext = if cfg!(target_os = "macos") {
        "dylib"
    } else if cfg!(windows) {
        "dll"
    } else {
        "so"
    };
    format!("{}_libretro.{ext}", core_name(c))
}

fn core_path(data: &Path, c: Console) -> PathBuf {
    data.join("cores").join(core_file(c))
}

/// BIOS do PS1 na pasta `system` (o SwanStation acha a certa pelo conteúdo).
fn ps1_bios(data: &Path) -> Option<String> {
    let rd = std::fs::read_dir(data.join("system")).ok()?;
    rd.flatten()
        .filter(|e| e.metadata().is_ok_and(|m| m.len() == 512 * 1024))
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .find(|n| n.to_lowercase().ends_with(".bin"))
}

/// Copia BIOS de PS1 (scph*.bin de 512 KB) achadas nas pastas do usuário para `system`.
fn import_bios(data: &Path, folders: &[PathBuf]) {
    fn walk(dir: &Path, depth: u32, out: &mut Vec<PathBuf>) {
        let Ok(rd) = std::fs::read_dir(dir) else { return };
        for e in rd.flatten() {
            let p = e.path();
            let name = e.file_name().to_string_lossy().to_lowercase();
            if p.is_dir() {
                if depth < 4 && !name.starts_with('.') {
                    walk(&p, depth + 1, out);
                }
            } else if name.starts_with("scph") && name.ends_with(".bin") && e.metadata().is_ok_and(|m| m.len() == 512 * 1024) {
                out.push(p);
            }
        }
    }
    let mut found = vec![];
    for f in folders {
        walk(f, 0, &mut found);
    }
    let sys = data.join("system");
    for p in found {
        let name = p.file_name().unwrap().to_string_lossy().to_lowercase();
        let dest = sys.join(&name);
        if !dest.exists() && std::fs::create_dir_all(&sys).is_ok() && std::fs::copy(&p, &dest).is_ok() {
            eprintln!("BIOS do PS1 copiada: {}", dest.display());
        }
    }
}

/// Baixa o core do buildbot oficial do libretro, se ainda não estiver na pasta de dados.
fn ensure_core(data: &Path, c: Console) -> Result<PathBuf> {
    let dest = core_path(data, c);
    if dest.exists() {
        return Ok(dest);
    }
    let plat = match (std::env::consts::OS, std::env::consts::ARCH) {
        ("macos", "aarch64") => "apple/osx/arm64",
        ("macos", "x86_64") => "apple/osx/x86_64",
        ("linux", "x86_64") => "linux/x86_64",
        ("windows", "x86_64") => "windows/x86_64",
        (os, arch) => bail!("ainda não há emulador pronto para {os}/{arch}"),
    };
    let file = core_file(c);
    let url = format!("https://buildbot.libretro.com/nightly/{plat}/latest/{file}.zip");
    eprintln!("baixando o emulador: {url}");
    let mut body = Vec::new();
    ureq::get(&url).call().context("falha ao baixar o emulador")?.into_reader().read_to_end(&mut body)?;
    let mut z = zip::ZipArchive::new(std::io::Cursor::new(body))?;
    let mut f = z.by_name(&file).context("o pacote do emulador não tem o arquivo esperado")?;
    std::fs::create_dir_all(dest.parent().unwrap())?;
    let tmp = dest.with_extension("part");
    std::io::copy(&mut f, &mut std::fs::File::create(&tmp)?)?;
    std::fs::rename(&tmp, &dest)?;
    Ok(dest)
}

use std::io::Read as _;

fn runtime_bin() -> PathBuf {
    let exe = std::env::current_exe().unwrap_or_default();
    exe.with_file_name(if cfg!(windows) { "arkan-run.exe" } else { "arkan-run" })
}

fn launch(hub: &Arc<Mutex<Hub>>, id: &str) -> Result<()> {
    let (game, data) = {
        let h = hub.lock().unwrap();
        if h.playing.is_some() {
            bail!("já tem um jogo aberto");
        }
        let g = h.games.iter().find(|g| g.id == id).cloned().context("jogo não encontrado")?;
        (g, h.data.clone())
    };
    if game.console == Console::Ps1 && ps1_bios(&data).is_none() {
        bail!("falta a BIOS do PS1: coloque o arquivo (ex.: SCPH1001.BIN) numa das suas pastas de jogos e procure de novo");
    }
    let core = ensure_core(&data, game.console)?;
    let bin = runtime_bin();
    if !bin.exists() {
        bail!("não achei o arkan-run em {} (rode cargo build -p arkan-run)", bin.display());
    }
    let mut child = Command::new(&bin)
        .arg("--core")
        .arg(&core)
        .arg("--rom")
        .arg(&game.path)
        .arg("--data")
        .arg(&data)
        .spawn()
        .with_context(|| format!("não foi possível abrir {}", bin.display()))?;
    {
        let mut h = hub.lock().unwrap();
        h.playing = Some(Playing { id: game.id.clone(), title: game.title.clone(), started: Instant::now() });
        h.last_error = None;
    }
    let hub = hub.clone();
    std::thread::spawn(move || {
        let status = child.wait();
        let mut h = hub.lock().unwrap();
        if let Some(p) = h.playing.take() {
            let secs = p.started.elapsed().as_secs();
            let st = h.stats.entry(p.id).or_default();
            st.last = now();
            st.seconds += secs;
            h.save();
        }
        match status {
            Ok(s) if !s.success() && s.code().is_some() => {
                h.last_error = Some(format!("o jogo fechou com erro ({s})"));
            }
            Err(e) => h.last_error = Some(format!("o jogo fechou com erro: {e}")),
            _ => {}
        }
    });
    Ok(())
}

// ---------------------------------------------------------------------------
// Pastas sugeridas
// ---------------------------------------------------------------------------

fn suggestions(hub: &Hub) -> serde_json::Value {
    let home = dirs::home_dir().unwrap_or_default();
    let mut cands: Vec<PathBuf> = ["Jogos", "Games", "ROMs", "roms", "Emulação", "Emulation", "Downloads", "Documentos/ROMs", "Documents/ROMs"]
        .iter()
        .map(|d| home.join(d))
        .collect();
    cands.dedup();
    let list: Vec<_> = cands
        .into_iter()
        .filter(|p| p.is_dir())
        .map(|p| {
            let games = arkan_library::scan(std::slice::from_ref(&p));
            let added = hub.config.folders.contains(&p);
            let label = p.strip_prefix(&home).map(|r| format!("~/{}", r.display())).unwrap_or_else(|_| p.display().to_string());
            serde_json::json!({"path": p, "label": label, "count": games.len(), "added": added,
                "titles": games.iter().take(4).map(|g| g.title.clone()).collect::<Vec<_>>()})
        })
        .collect();
    serde_json::json!(list)
}

// ---------------------------------------------------------------------------
// HTTP
// ---------------------------------------------------------------------------

fn json(v: serde_json::Value, code: u16) -> Response<std::io::Cursor<Vec<u8>>> {
    Response::from_data(serde_json::to_vec(&v).unwrap())
        .with_status_code(code)
        .with_header(Header::from_bytes("Content-Type", "application/json; charset=utf-8").unwrap())
        .with_header(Header::from_bytes("Cache-Control", "no-store").unwrap())
}

fn err(e: impl std::fmt::Display) -> Response<std::io::Cursor<Vec<u8>>> {
    json(serde_json::json!({"error": e.to_string()}), 400)
}

fn body_json(req: &mut Request) -> serde_json::Value {
    let mut s = String::new();
    let _ = req.as_reader().read_to_string(&mut s);
    serde_json::from_str(&s).unwrap_or(serde_json::Value::Null)
}

fn content_type(p: &Path) -> &'static str {
    match p.extension().and_then(|e| e.to_str()).unwrap_or("") {
        "html" => "text/html; charset=utf-8",
        "js" => "text/javascript; charset=utf-8",
        "css" => "text/css; charset=utf-8",
        "svg" => "image/svg+xml",
        "png" => "image/png",
        "woff2" => "font/woff2",
        "json" => "application/json",
        _ => "application/octet-stream",
    }
}

fn serve_static(ui: &Path, url: &str) -> Response<std::io::Cursor<Vec<u8>>> {
    let rel = url.split('?').next().unwrap_or("/").trim_start_matches('/');
    let rel = if rel.is_empty() { "index.html" } else { rel };
    if rel.split('/').any(|c| c == "..") {
        return err("caminho inválido");
    }
    let p = ui.join(rel);
    let p = if p.is_file() { p } else { ui.join("index.html") };
    match std::fs::read(&p) {
        Ok(b) => Response::from_data(b).with_header(Header::from_bytes("Content-Type", content_type(&p)).unwrap()),
        Err(_) => Response::from_string(format!(
            "Interface não encontrada em {}. Rode: cd apps/hub && npm install && npm run build",
            ui.display()
        ))
        .with_status_code(500),
    }
}

fn handle(hub: &Arc<Mutex<Hub>>, ui: &Path, mut req: Request) {
    let url = req.url().to_string();
    let path = url.split('?').next().unwrap_or("").to_string();
    let resp = match (req.method().clone(), path.as_str()) {
        (Method::Get, "/api/state") => json(hub.lock().unwrap().state_json(), 200),
        (Method::Get, "/api/suggest") => json(suggestions(&hub.lock().unwrap()), 200),
        (Method::Post, "/api/folders") => {
            let b = body_json(&mut req);
            let raw = b["path"].as_str().unwrap_or("").trim().to_string();
            let p = match raw.strip_prefix("~/") {
                Some(r) => dirs::home_dir().unwrap_or_default().join(r),
                None => PathBuf::from(&raw),
            };
            if raw.is_empty() || !p.is_dir() {
                err(format!("a pasta {raw} não existe"))
            } else {
                let found = arkan_library::scan(std::slice::from_ref(&p));
                let mut h = hub.lock().unwrap();
                let before: Vec<String> = h.games.iter().map(|g| g.id.clone()).collect();
                if !h.config.folders.contains(&p) {
                    h.config.folders.push(p.clone());
                }
                h.rescan();
                h.save();
                let new: Vec<_> = found.iter().filter(|g| !before.contains(&g.id)).map(|g| g.id.clone()).collect();
                json(serde_json::json!({"found": found.len(), "new": new, "state": h.state_json()}), 200)
            }
        }
        (Method::Post, "/api/folders/remove") => {
            let b = body_json(&mut req);
            let p = PathBuf::from(b["path"].as_str().unwrap_or(""));
            let mut h = hub.lock().unwrap();
            h.config.folders.retain(|f| f != &p);
            h.rescan();
            h.save();
            json(h.state_json(), 200)
        }
        (Method::Post, "/api/video") => {
            let b = body_json(&mut req);
            let h = hub.lock().unwrap();
            let mut v = arkan_library::Video::load(&h.data);
            if let Some(x) = b["scanlines"].as_bool() {
                v.scanlines = x;
            }
            if let Some(x) = b["fullscreen"].as_bool() {
                v.fullscreen = x;
            }
            if let Some(x) = b["scale"].as_u64() {
                v.scale = (x as u32).clamp(1, 8);
            }
            match v.save(&h.data) {
                Ok(()) => json(h.state_json(), 200),
                Err(e) => err(format!("não foi possível gravar os ajustes: {e}")),
            }
        }
        (Method::Post, "/api/ra/login") => {
            let b = body_json(&mut req);
            let user = b["username"].as_str().unwrap_or("").trim().to_string();
            let pass = b["password"].as_str().unwrap_or("").to_string();
            if user.is_empty() || pass.is_empty() {
                err("preencha usuário e senha")
            } else {
                // a senha só passa por aqui a caminho do RetroAchievements; guardamos o token
                match arkan_cheevos::login_with_password(&user, &pass) {
                    Ok(acc) => {
                        let h = hub.lock().unwrap();
                        match acc.save(&h.data) {
                            Ok(()) => json(h.state_json(), 200),
                            Err(e) => err(format!("não foi possível gravar a conta: {e}")),
                        }
                    }
                    Err(e) => err(e),
                }
            }
        }
        (Method::Post, "/api/ra/logout") => {
            let h = hub.lock().unwrap();
            arkan_cheevos::Account::remove(&h.data);
            json(h.state_json(), 200)
        }
        (Method::Post, "/api/library/clear") => {
            // Só esquece as pastas: arquivos, saves e tempo de jogo ficam no disco.
            let mut h = hub.lock().unwrap();
            h.config.folders.clear();
            h.rescan();
            h.save();
            json(h.state_json(), 200)
        }
        (Method::Post, "/api/rescan") => {
            let mut h = hub.lock().unwrap();
            h.rescan();
            json(h.state_json(), 200)
        }
        (Method::Post, "/api/launch") => {
            let b = body_json(&mut req);
            let id = b["id"].as_str().unwrap_or("").to_string();
            match launch(hub, &id) {
                Ok(()) => json(hub.lock().unwrap().state_json(), 200),
                Err(e) => {
                    hub.lock().unwrap().last_error = Some(format!("{e:#}"));
                    err(format!("{e:#}"))
                }
            }
        }
        (Method::Get, _) => serve_static(ui, &url),
        _ => err("rota desconhecida"),
    };
    let _ = req.respond(resp);
}

fn find_ui() -> PathBuf {
    let mut dir = std::env::current_exe().ok().and_then(|p| p.parent().map(Path::to_path_buf));
    while let Some(d) = dir {
        let c = d.join("apps/hub/dist");
        if c.is_dir() {
            return c;
        }
        dir = d.parent().map(Path::to_path_buf);
    }
    PathBuf::from("apps/hub/dist")
}

/// Abre a interface numa janela de app (Chrome/Chromium/Edge em modo --app) ou no navegador padrão.
fn open_ui(url: &str) {
    let app_browsers: &[&str] = if cfg!(target_os = "macos") {
        &["/Applications/Google Chrome.app/Contents/MacOS/Google Chrome", "/Applications/Chromium.app/Contents/MacOS/Chromium"]
    } else {
        &["google-chrome", "google-chrome-stable", "chromium", "chromium-browser", "microsoft-edge"]
    };
    for b in app_browsers {
        let dir = std::env::temp_dir().join("arkan-hub-window");
        let ok = Command::new(b)
            .arg(format!("--app={url}"))
            .arg("--window-size=1280,760")
            .arg(format!("--user-data-dir={}", dir.display()))
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .spawn()
            .is_ok();
        if ok {
            return;
        }
    }
    let opener = if cfg!(target_os = "macos") { "open" } else if cfg!(windows) { "explorer" } else { "xdg-open" };
    let _ = Command::new(opener).arg(url).spawn();
}

fn main() -> Result<()> {
    let mut a = pico_args::Arguments::from_env();
    if a.contains(["-h", "--help"]) {
        print!("{HELP}");
        return Ok(());
    }
    let port: u16 = a.opt_value_from_str("--port")?.unwrap_or(7878);
    let no_open = a.contains("--no-open");
    let ui: PathBuf = a.opt_value_from_str("--ui")?.unwrap_or_else(find_ui);
    let data: PathBuf = a
        .opt_value_from_str("--data")?
        .unwrap_or_else(|| dirs::data_dir().unwrap_or_else(|| PathBuf::from(".")).join("arkan"));
    std::fs::create_dir_all(&data)?;

    let hub = Arc::new(Mutex::new(Hub::load(data.clone())));
    std::thread::spawn({
        let hub = hub.clone();
        move || watch_folders(hub)
    });
    let server = Server::http(("127.0.0.1", port)).map_err(|e| anyhow::anyhow!("porta {port} ocupada? {e}"))?;
    let url = format!("http://127.0.0.1:{port}/");
    println!("Arkan · {url}");
    println!("dados em {}", data.display());
    println!("interface em {}", ui.display());
    if !no_open {
        open_ui(&url);
    }
    for req in server.incoming_requests() {
        let hub = hub.clone();
        let ui = ui.clone();
        // Escanear pastas pode demorar: cada pedido roda na sua própria thread.
        std::thread::spawn(move || handle(&hub, &ui, req));
    }
    Ok(())
}
