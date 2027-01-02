//! arkan-hub: servidor local do hub.
//!
//! Serve a interface (apps/hub) no navegador, mantém a biblioteca do usuário e
//! abre o `arkan-run` quando um jogo é escolhido. No Mac, o `arkan-app` mostra a mesma
//! interface numa janela própria; no Linux e no Windows, ela abre numa janela do Chrome/Edge.
//!
//! Segurança: o servidor só escuta em 127.0.0.1, mas qualquer site aberto no navegador
//! consegue mandar pedidos para lá. Por isso todo pedido precisa do `Host` local, e todo
//! POST precisa da origem do próprio hub e do token desta execução, que só a página
//! servida por ele conhece (vai embutido no index.html).

mod covers;
mod free;
mod pad;
mod sync;
mod watch;

use anyhow::{bail, Context, Result};
use arkan_library::controls::Controls;
use arkan_library::{Console, Game};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::io::Read as _;
use std::path::{Component, Path, PathBuf};
use std::process::{Child, Command};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use tiny_http::{Header, Method, Request, Response, Server};

const HELP: &str = "\
arkan-hub: abre o hub do Arkan no navegador

USO:
  arkan-hub [--port 7878] [--no-open] [--ui <pasta>] [--data <pasta>]

  --port <n>      porta local [padrão: 7878]
  --no-open       não abre o navegador sozinho
  --ui <pasta>    interface compilada [padrão: apps/hub/dist]
  --data <pasta>  dados do Arkan (pastas, saves, emuladores) [padrão: pasta de dados do sistema]
  --token <t>     token fixo dos pedidos (desenvolvimento com o Vite) [padrão: aleatório]
";

// ---------------------------------------------------------------------------
// Estado persistido
// ---------------------------------------------------------------------------

#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
struct Config {
    folders: Vec<PathBuf>,
    /// A primeira abertura já passou pela recomendação de tela (ou o jogador a dispensou).
    setup_done: bool,
    /// Pasta sincronizada (Syncthing, Dropbox...) para levar os saves entre computadores.
    sync_dir: Option<PathBuf>,
    /// ⌂ três vezes no controle abre o Arkan fechado (o `arkan-watch`, `watch.rs`).
    pad_launch: bool,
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
    pid: u32,
    /// Processo do jogo, para o "Forçar fechar".
    child: Arc<Mutex<Child>>,
}

#[derive(Default, Clone, Serialize)]
struct SyncStatus {
    /// Última sincronização, em segundos desde 1970.
    last: u64,
    pulled: usize,
    pushed: usize,
    error: Option<String>,
}

struct Hub {
    data: PathBuf,
    config: Config,
    stats: HashMap<String, Stat>,
    games: Vec<Game>,
    /// Primeira busca nas pastas ainda rodando: a interface mostra "procurando" em vez de
    /// "biblioteca vazia".
    scanning: bool,
    playing: Option<Playing>,
    /// Um jogo está sendo aberto (download do emulador, extração): bloqueia outro launch.
    launching: bool,
    /// Último erro ao abrir um jogo (mostrado na interface) e um contador que muda a cada
    /// erro novo, para a interface avisar uma vez só.
    last_error: Option<String>,
    error_seq: u64,
    /// Jogos que apareceram sozinhos nas pastas: (contador, títulos). A interface avisa
    /// quando o contador muda.
    added: (u64, Vec<String>),
    /// Arquivos das pastas que não viraram jogo, com o motivo; e, como em `added`, um
    /// contador e os nomes dos que apareceram agora, para a interface avisar uma vez.
    skipped: Vec<arkan_library::Skipped>,
    skipped_new: (u64, Vec<String>),
    sync: SyncStatus,
}

/// Caminho para mostrar: "~/Downloads" em vez do caminho inteiro da pasta pessoal.
fn tilde(p: &Path) -> String {
    let home = dirs::home_dir().unwrap_or_default();
    match p.strip_prefix(&home) {
        Ok(r) if !home.as_os_str().is_empty() => format!("~{}{}", std::path::MAIN_SEPARATOR, r.display()),
        _ => p.display().to_string(),
    }
}

fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

/// Trava o hub mesmo que outra thread tenha entrado em pânico com ele travado: um arquivo
/// estranho numa pasta não pode derrubar o servidor inteiro.
fn lock(h: &Mutex<Hub>) -> MutexGuard<'_, Hub> {
    h.lock().unwrap_or_else(|e| e.into_inner())
}

impl Hub {
    fn load(data: PathBuf) -> Self {
        let config: Config = read_json(&data.join("config.json")).unwrap_or_default();
        let stats = read_json(&data.join("stats.json")).unwrap_or_default();
        // A busca nas pastas fica para depois de o servidor subir (`main`): ler a pasta
        // Downloads, por exemplo, faz o macOS perguntar se pode, e a abertura não pode ficar
        // presa esperando essa resposta.
        let scanning = !config.folders.is_empty();
        Hub {
            data,
            config,
            stats,
            games: Vec::new(),
            scanning,
            playing: None,
            launching: false,
            last_error: None,
            error_seq: 0,
            added: (0, vec![]),
            skipped: Vec::new(),
            skipped_new: (0, vec![]),
            sync: SyncStatus::default(),
        }
    }

    fn save(&self) {
        write_json(&self.data.join("config.json"), &self.config);
        write_json(&self.data.join("stats.json"), &self.stats);
    }

    fn set_error(&mut self, msg: String) {
        self.last_error = Some(msg);
        self.error_seq += 1;
    }

    /// Nome dos saves do jogo: o do arquivo, menos no `EBOOT.PBP` do PSP (todo homebrew
    /// tem esse nome), que usa o nome do jogo. O hub passa esse nome ao runtime (`--stem`).
    fn save_stem(g: &Game) -> String {
        arkan_library::save_stem(&Self::file_stem(g), &g.name)
    }

    /// Nome do arquivo do jogo sem extensão (o de dentro do .zip, se for o caso): o que o
    /// runtime usa quando não recebe `--stem`.
    fn file_stem(g: &Game) -> String {
        let f = g.inner.clone().unwrap_or_else(|| g.path.file_name().unwrap_or_default().to_string_lossy().into_owned());
        let f = Path::new(&f).file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or(f);
        Path::new(&f).file_stem().unwrap_or_default().to_string_lossy().into_owned()
    }

    /// Pontos do jogador no RetroAchievements. Os da conta são os do login; os retratos que o
    /// runtime grava a cada jogo trazem o total do perfil naquela hora: vale o mais recente.
    /// `all` vem do mais recente para o mais antigo.
    fn ra_score(account: Option<&arkan_cheevos::Account>, all: &[(String, arkan_cheevos::GameProgress)]) -> u32 {
        all.first().map(|(_, p)| p.score).unwrap_or(0).max(account.map(|a| a.score).unwrap_or(0))
    }

    /// Tela de conquistas: os retratos gravados pelo runtime, ligados aos jogos da biblioteca.
    fn achievements_json(&self) -> serde_json::Value {
        let account = arkan_cheevos::Account::load(&self.data);
        let mut all = arkan_cheevos::GameProgress::load_all(&self.data);
        all.sort_by_key(|(_, p)| std::cmp::Reverse(p.updated));
        let score = Self::ra_score(account.as_ref(), &all);
        let games: Vec<_> = all
            .into_iter()
            .map(|(stem, p)| {
                let g = self.games.iter().find(|g| Self::save_stem(g) == stem);
                serde_json::json!({
                    "stem": stem,
                    "game": g.map(|g| g.id.clone()),
                    "console": g.map(|g| g.console),
                    "thumb": g.map(|g| arkan_library::thumbnail_name(&g.name)),
                    "system": g.map(|g| g.console.thumbnails_system()),
                    "title": p.title,
                    "image": p.image,
                    "game_id": p.game_id,
                    "unlocked": p.unlocked(),
                    "total": p.achievements.len(),
                    "points": p.points_unlocked(),
                    "points_total": p.points_total(),
                    "updated": p.updated,
                    "achievements": p.achievements,
                })
            })
            .collect();
        let pending = arkan_cheevos::load_pending(&self.data);
        serde_json::json!({
            // conquistas feitas sem internet que ainda não chegaram ao site
            "pending": pending.iter().filter(|p| account.as_ref().is_some_and(|a| a.username == p.user)).count(),
            "user": account.map(|a| serde_json::json!({"username": a.username, "score": score})),
            "games": games,
        })
    }

    fn state_json(&self) -> serde_json::Value {
        let saves = self.data.join("saves");
        let games: Vec<_> = self
            .games
            .iter()
            .map(|g| {
                let st = self.stats.get(&g.id).cloned().unwrap_or_default();
                let stem = Self::save_stem(g);
                let gs = arkan_library::GameSettings::load(&self.data, &stem);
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
                    // "Continuar de onde parou": estado gravado sozinho ao sair do jogo
                    "has_resume": saves.join(format!("{stem}.auto.state")).exists(),
                    // ponto de "continuar" da sessão anterior (segundos desde 1970), para voltar a ele
                    "prev_resume": std::fs::metadata(saves.join(format!("{stem}.auto.prev.state")))
                        .and_then(|m| m.modified())
                        .ok()
                        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                        .map(|d| d.as_secs()),
                    // ajustes só deste jogo; null segue o geral
                    "settings": {"resolution": gs.resolution, "widescreen": gs.widescreen},
                    // ajuste de compatibilidade da lista do Arkan (o id do PS2 é o código do disco)
                    "compat": arkan_library::compat::find(g.console, Some(&g.id), &g.name).map(|f| serde_json::json!({
                        "fix": f.fix,
                        "reason": f.reason,
                        "issue": f.issue,
                        "resolution": f.resolution,
                        "on": gs.compat != Some(false),
                    })),
                    "cheevos": arkan_cheevos::GameProgress::load(&self.data, &stem)
                        .map(|p| serde_json::json!({"unlocked": p.unlocked(), "total": p.achievements.len()})),
                })
            })
            .collect();
        let cores: serde_json::Map<String, serde_json::Value> =
            ALL_CONSOLES.iter().map(|c| (console_key(*c).to_string(), core_path(&self.data, *c).exists().into())).collect();
        // passos de resolução de cada console que tem o ajuste (a tela percorre os mesmos do menu do jogo)
        let resolution_steps: serde_json::Map<String, serde_json::Value> = ALL_CONSOLES
            .iter()
            .map(|c| (console_key(*c).to_string(), arkan_library::game_settings::resolution_steps(*c).into()))
            .filter(|(_, v): &(String, serde_json::Value)| v.as_array().is_some_and(|a| !a.is_empty()))
            .collect();
        serde_json::json!({
            // null em computador sem bateria; o hub mostra ao lado do relógio
            "battery": battery(),
            "pads": pad::power(),
            "folders": self.config.folders,
            // jogos por pasta, para a tela "Adicionar jogos" mostrar o que cada uma trouxe
            "folder_games": self.config.folders.iter().map(|f| self.games.iter().filter(|g| g.path.starts_with(f)).count()).collect::<Vec<_>>(),
            "games": games,
            "scanning": self.scanning,
            // pid: o app traz a janela do jogo para a frente quando o usuário volta para o Arkan
            "playing": self.playing.as_ref().map(|p| serde_json::json!({"id": p.id, "title": p.title, "for": p.started.elapsed().as_secs(), "pid": p.pid})),
            "launching": self.launching,
            "core_ready": core_path(&self.data, Console::Snes).exists(),
            "cores": cores,
            "resolution_steps": resolution_steps,
            "ps1_bios": ps1_bios(&self.data),
            "ps2_bios": ps2_bios(&self.data),
            "vulkan": vulkan_ready(),
            "video": arkan_library::Video::load(&self.data),
            // Primeira abertura: a interface recomenda widescreen e resoluções para a tela.
            // Quem já tem video.json (de uma versão anterior) não é perguntado.
            "setup": {
                "show": !self.config.setup_done && !self.data.join("video.json").exists(),
                "chip": chip_name(),
            },
            "controls": Controls::load(&self.data),
            "data_dir": self.data,
            "version": env!("CARGO_PKG_VERSION"),
            // só o nome e os pontos: o token nunca sai do servidor local
            "ra": arkan_cheevos::Account::load(&self.data).map(|a| {
                let mut all = arkan_cheevos::GameProgress::load_all(&self.data);
                all.sort_by_key(|(_, p)| std::cmp::Reverse(p.updated));
                serde_json::json!({"username": a.username, "score": Self::ra_score(Some(&a), &all)})
            }),
            "error": self.last_error,
            "error_seq": self.error_seq,
            "added": {"seq": self.added.0, "titles": self.added.1},
            // ⌂ três vezes abre o Arkan; "ready": esta instalação trouxe o arkan-watch
            "pad_launch": {"on": self.config.pad_launch, "ready": watch::exe().is_some()},
            // arquivos que ficaram de fora: nome, pasta (já pronta para mostrar) e por quê
            "skipped": self.skipped.iter().map(|s| serde_json::json!({
                "file": s.path.file_name().map(|n| n.to_string_lossy().into_owned()),
                "dir": s.path.parent().map(tilde),
                "reason": s.reason,
            })).collect::<Vec<_>>(),
            "skipped_new": {"seq": self.skipped_new.0, "files": self.skipped_new.1},
            "sync": {
                "dir": self.config.sync_dir,
                "last": self.sync.last,
                "pulled": self.sync.pulled,
                "pushed": self.sync.pushed,
                "error": self.sync.error,
            },
        })
    }
}

const ALL_CONSOLES: [Console; 6] = [Console::Snes, Console::Ps1, Console::Ps2, Console::N64, Console::Gba, Console::Psp];

fn console_key(c: Console) -> &'static str {
    match c {
        Console::Snes => "SNES",
        Console::Ps1 => "PS1",
        Console::Ps2 => "PS2",
        Console::N64 => "N64",
        Console::Gba => "GBA",
        Console::Psp => "PSP",
    }
}

/// Reescaneia as pastas fora do lock (ler centenas de ROMs demora) e troca o resultado.
fn rescan(hub: &Mutex<Hub>) {
    let (folders, data) = {
        let h = lock(hub);
        (h.config.folders.clone(), h.data.clone())
    };
    let (games, skipped) = arkan_library::scan_report(&folders);
    import_bios(&data, &folders);
    let mut h = lock(hub);
    if h.config.folders == folders {
        h.games = games;
        h.skipped = skipped;
    }
}

// ---------------------------------------------------------------------------
// Sincronização de saves
// ---------------------------------------------------------------------------

/// Sincroniza se houver pasta configurada e nenhum jogo aberto. O trabalho roda fora do lock.
fn sync_now(hub: &Mutex<Hub>) {
    let (data, dir) = {
        let h = lock(hub);
        if h.playing.is_some() {
            return; // o runtime está gravando os saves
        }
        match &h.config.sync_dir {
            Some(d) => (h.data.clone(), d.clone()),
            None => return,
        }
    };
    let res = sync::run(&data, &dir);
    let mut h = lock(hub);
    h.sync.last = now();
    match res {
        Ok(r) => {
            if r.pulled + r.pushed > 0 {
                println!("saves sincronizados: {} trazidos, {} levados", r.pulled, r.pushed);
            }
            h.sync = SyncStatus { last: now(), pulled: r.pulled, pushed: r.pushed, error: None };
        }
        Err(e) => h.sync.error = Some(format!("não foi possível sincronizar: {e}")),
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
/// Conquistas feitas sem internet: o hub tenta enviar de tempos em tempos, mesmo
/// sem jogo aberto (com jogo aberto, quem envia é o runtime).
fn send_offline_cheevos(hub: Arc<Mutex<Hub>>) {
    loop {
        let (data, playing) = {
            let h = lock(&hub);
            (h.data.clone(), h.playing.is_some())
        };
        if !playing && !arkan_cheevos::load_pending(&data).is_empty() {
            if let Some(acc) = arkan_cheevos::Account::load(&data) {
                let f = arkan_cheevos::flush_pending(&data, &acc, &arkan_cheevos::user_agent(None));
                if f.sent > 0 || f.dropped > 0 {
                    eprintln!("RetroAchievements: {} conquistas offline enviadas, {} recusadas, {} na fila", f.sent, f.dropped, f.left);
                }
            }
        }
        std::thread::sleep(Duration::from_secs(120));
    }
}

fn watch_folders(hub: Arc<Mutex<Hub>>) {
    let folders = || lock(&hub).config.folders.clone();
    let mut last = fingerprint(&folders());
    loop {
        std::thread::sleep(Duration::from_secs(3));
        let dirs = folders();
        let fp = fingerprint(&dirs);
        if fp == last {
            continue;
        }
        last = fp;
        let (games, skipped) = arkan_library::scan_report(&dirs);
        let data = lock(&hub).data.clone();
        import_bios(&data, &dirs);
        let mut h = lock(&hub);
        if h.config.folders != dirs {
            continue; // o usuário mexeu nas pastas no meio do scan; a próxima volta pega
        }
        let new: Vec<String> = games.iter().filter(|g| !h.games.iter().any(|o| o.id == g.id)).map(|g| g.title.clone()).collect();
        h.games = games;
        if !new.is_empty() {
            println!("jogos novos: {}", new.join(", "));
            h.added = (h.added.0 + 1, new);
        }
        // arquivo novo que não deu para abrir (ex.: download que parou no meio): avisa uma vez
        let left: Vec<String> = skipped
            .iter()
            .filter(|s| !h.skipped.iter().any(|o| o.path == s.path))
            .filter_map(|s| s.path.file_name().map(|n| n.to_string_lossy().into_owned()))
            .collect();
        h.skipped = skipped;
        if !left.is_empty() {
            h.skipped_new = (h.skipped_new.0 + 1, left);
        }
    }
}

/// Lê um JSON. Se o arquivo existe mas está estragado, guarda uma cópia (`.bak`) e avisa,
/// em vez de cair calado no padrão e sobrescrever tudo no próximo save.
fn read_json<T: for<'a> Deserialize<'a>>(p: &Path) -> Option<T> {
    let bytes = std::fs::read(p).ok()?;
    match serde_json::from_slice(&bytes) {
        Ok(v) => Some(v),
        Err(e) => {
            let bak = p.with_extension(format!("json.bak-{}", now()));
            let _ = std::fs::rename(p, &bak);
            eprintln!("{} estava corrompido ({e}); cópia guardada em {}", p.display(), bak.display());
            None
        }
    }
}

fn write_json<T: Serialize>(p: &Path, v: &T) {
    let res = serde_json::to_vec_pretty(v).map_err(std::io::Error::other).and_then(|s| arkan_library::write_atomic(p, &s));
    if let Err(e) = res {
        eprintln!("não foi possível gravar {}: {e}", p.display());
    }
}

// ---------------------------------------------------------------------------
// Emulador (core) e runtime
// ---------------------------------------------------------------------------

/// Emulador (core libretro) de cada console: bsnes no SNES, SwanStation no PS1,
/// Mupen64Plus-Next (angrylion na nativa, paraLLEl-RDP acima) no N64, mGBA no GBA,
/// ParaLLEl PS2 (PCSX2, pela GPU com Vulkan) no PS2 e PPSSPP (Vulkan) no PSP.
fn core_name(c: Console) -> &'static str {
    match c {
        Console::Snes => "bsnes",
        Console::Ps1 => "swanstation",
        Console::N64 => "mupen64plus_next",
        Console::Gba => "mgba",
        Console::Ps2 => "pcsx2",
        Console::Psp => "ppsspp",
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

/// Onde fica o emulador. O que vem dentro do app (`Contents/Resources/cores`, os de PS2 e N64
/// já com os ajustes do Arkan) vale mais que o da pasta de dados, para uma versão nova do app
/// trazer a sua; sem ele, o da pasta de dados, baixado do buildbot ou compilado pelos scripts.
fn core_path(data: &Path, c: Console) -> PathBuf {
    let file = core_file(c);
    if let Some(b) = runtime_bin().parent().map(|d| d.join("../Resources/cores").join(&file)).filter(|p| p.exists()) {
        return b;
    }
    data.join("cores").join(file)
}

/// BIOS do PS1 na pasta `system` (o SwanStation acha a certa pelo conteúdo).
fn ps1_bios(data: &Path) -> Option<String> {
    let rd = std::fs::read_dir(data.join("system")).ok()?;
    rd.flatten()
        .filter(|e| e.metadata().is_ok_and(|m| m.len() == PS1_BIOS_SIZE))
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .find(|n| n.to_lowercase().ends_with(".bin"))
}

/// BIOS do PS2 na pasta onde o ParaLLEl PS2 procura (`system/pcsx2/bios`).
fn ps2_bios(data: &Path) -> Option<String> {
    let mut names: Vec<String> = std::fs::read_dir(data.join("system/pcsx2/bios"))
        .ok()?
        .flatten()
        .filter(|e| e.metadata().is_ok_and(|m| m.len() == PS2_BIOS_SIZE))
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .filter(|n| n.to_lowercase().ends_with(".bin"))
        .collect();
    names.sort();
    names.into_iter().next()
}

const PS1_BIOS_SIZE: u64 = 512 * 1024;
const PS2_BIOS_SIZE: u64 = 4 * 1024 * 1024;

/// Copia BIOS achadas nas pastas do usuário para a pasta de dados: PS1 (scph*.bin de
/// 512 KB) em `system`, PS2 (.bin de 4 MB, ex.: ps2-0230a-20080220.bin ou SCPH-70012.bin)
/// em `system/pcsx2/bios`. A cópia é atômica: um hub fechado no meio não deixa uma BIOS
/// pela metade que nunca seria copiada de novo.
fn import_bios(data: &Path, folders: &[PathBuf]) {
    fn walk(dir: &Path, depth: u32, out: &mut Vec<(PathBuf, u64)>) {
        let Ok(rd) = std::fs::read_dir(dir) else { return };
        for e in rd.flatten() {
            let p = e.path();
            let name = e.file_name().to_string_lossy().to_lowercase();
            let Ok(ft) = e.file_type() else { continue };
            if ft.is_dir() {
                if depth < 4 && !name.starts_with('.') {
                    walk(&p, depth + 1, out);
                }
                continue;
            }
            if !ft.is_file() || !name.ends_with(".bin") {
                continue;
            }
            let size = e.metadata().map(|m| m.len()).unwrap_or(0);
            let ps1 = size == PS1_BIOS_SIZE && name.starts_with("scph");
            let ps2 = size == PS2_BIOS_SIZE && (name.starts_with("scph") || name.contains("ps2") || name.contains("bios"));
            if ps1 || ps2 {
                out.push((p, size));
            }
        }
    }
    let mut found = vec![];
    for f in folders {
        walk(f, 0, &mut found);
    }
    for (p, size) in found {
        let (dir, label) = if size == PS1_BIOS_SIZE { (data.join("system"), "PS1") } else { (data.join("system/pcsx2/bios"), "PS2") };
        let Some(name) = p.file_name().map(|n| n.to_string_lossy().to_lowercase()) else { continue };
        let dest = dir.join(&name);
        if std::fs::metadata(&dest).is_ok_and(|m| m.len() == size) {
            continue;
        }
        match std::fs::read(&p).and_then(|b| arkan_library::write_atomic(&dest, &b)) {
            Ok(()) => eprintln!("BIOS do {label} copiada: {}", dest.display()),
            Err(e) => eprintln!("não foi possível copiar a BIOS {}: {e}", p.display()),
        }
    }
}

/// O PS2 renderiza pela GPU com Vulkan. No macOS o core procura o MoltenVK ao lado do
/// executável (`../Frameworks`, como num .app); em desenvolvimento, `scripts/macos-vulkan.sh`.
fn vulkan_ready() -> bool {
    if !cfg!(target_os = "macos") {
        return true; // Linux e Windows: o driver de vídeo já traz o Vulkan
    }
    let Some(dir) = runtime_bin().parent().map(|d| d.join("../Frameworks")) else { return false };
    dir.join("libvulkan.dylib").exists() || dir.join("libMoltenVK.dylib").exists()
}

/// Um download de emulador por vez: dois launches seguidos escreveriam no mesmo arquivo.
static CORE_DOWNLOAD: Mutex<()> = Mutex::new(());

/// Baixa o core do buildbot oficial do libretro, se ainda não estiver na pasta de dados.
fn ensure_core(data: &Path, c: Console) -> Result<PathBuf> {
    let _one_at_a_time = CORE_DOWNLOAD.lock().unwrap_or_else(|e| e.into_inner());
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
    let agent = ureq::AgentBuilder::new().timeout_connect(Duration::from_secs(15)).timeout_read(Duration::from_secs(60)).build();
    let mut body = Vec::new();
    agent
        .get(&url)
        .call()
        .context("falha ao baixar o emulador")?
        .into_reader()
        .take(512 * 1024 * 1024)
        .read_to_end(&mut body)?;
    let mut z = zip::ZipArchive::new(std::io::Cursor::new(body))?;
    let mut f = z.by_name(&file).context("o pacote do emulador não tem o arquivo esperado")?;
    let mut bytes = Vec::new();
    f.read_to_end(&mut bytes)?;
    arkan_library::write_atomic(&dest, &bytes)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(&dest, std::fs::Permissions::from_mode(0o755));
    }
    Ok(dest)
}

/// Arquivos que o PPSSPP lê de `system/PPSSPP` (fontes do sistema do PSP, desenhos dos
/// diálogos do console, `compat.ini` com os ajustes por jogo do próprio PPSSPP). Vêm do
/// buildbot do libretro, como o core, na primeira vez que um jogo de PSP abre. O
/// `ppge_atlas.zim` é gravado por último: sem ele, o pacote é baixado de novo.
fn ensure_psp_assets(data: &Path) -> Result<()> {
    let _one_at_a_time = CORE_DOWNLOAD.lock().unwrap_or_else(|e| e.into_inner());
    let system = data.join("system");
    const LAST: &str = "PPSSPP/ppge_atlas.zim";
    if system.join(LAST).exists() {
        return Ok(());
    }
    let url = "https://buildbot.libretro.com/assets/system/PPSSPP.zip";
    eprintln!("baixando os arquivos do PSP: {url}");
    let agent = ureq::AgentBuilder::new().timeout_connect(Duration::from_secs(15)).timeout_read(Duration::from_secs(60)).build();
    let mut body = Vec::new();
    agent
        .get(url)
        .call()
        .context("falha ao baixar os arquivos do PSP")?
        .into_reader()
        .take(128 * 1024 * 1024)
        .read_to_end(&mut body)?;
    let mut z = zip::ZipArchive::new(std::io::Cursor::new(body))?;
    let mut last = None;
    for i in 0..z.len() {
        let mut f = z.by_index(i)?;
        // só caminhos dentro de PPSSPP/, sem ".." nem absolutos
        let Some(rel) = f.enclosed_name().filter(|p| p.starts_with("PPSSPP")) else { continue };
        if f.is_dir() {
            continue;
        }
        let mut bytes = Vec::new();
        f.read_to_end(&mut bytes)?;
        if rel == Path::new(LAST) {
            last = Some(bytes);
            continue;
        }
        arkan_library::write_atomic(&system.join(rel), &bytes)?;
    }
    let last = last.context("o pacote do PSP não tem os arquivos esperados")?;
    arkan_library::write_atomic(&system.join(LAST), &last)?;
    Ok(())
}

/// Posição e tamanho da janela do app (`window.json`, gravado pelo `arkan-app`) no
/// formato do `--window` do runtime. Só vale quando o hub foi aberto pelo app.
fn app_window(data: &Path) -> Option<String> {
    std::env::var_os("ARKAN_APP")?;
    let v: serde_json::Value = serde_json::from_slice(&std::fs::read(data.join("window.json")).ok()?).ok()?;
    let n = |k: &str| v[k].as_f64();
    let fs = if v["fs"].as_bool() == Some(true) { ",1" } else { "" };
    Some(format!("{},{},{},{}{fs}", n("x")?, n("y")?, n("w")?, n("h")?))
}

fn runtime_bin() -> PathBuf {
    let exe = std::env::current_exe().unwrap_or_default();
    exe.with_file_name(if cfg!(windows) { "arkan-run.exe" } else { "arkan-run" })
}

fn launch(hub: &Arc<Mutex<Hub>>, id: &str, resume: bool) -> Result<()> {
    // Marca "abrindo" no mesmo lock em que confere: dois cliques seguidos não abrem dois jogos.
    let (game, data) = {
        let mut h = lock(hub);
        if h.playing.is_some() || h.launching {
            bail!("já tem um jogo abrindo ou aberto");
        }
        let g = h.games.iter().find(|g| g.id == id).cloned().context("jogo não encontrado")?;
        h.launching = true;
        (g, h.data.clone())
    };
    let started = (|| -> Result<Child> {
        if game.console == Console::Ps1 && ps1_bios(&data).is_none() {
            bail!("falta a BIOS do PS1: coloque o arquivo (ex.: SCPH1001.BIN) numa das suas pastas de jogos e procure de novo");
        }
        if game.console == Console::Ps2 && ps2_bios(&data).is_none() {
            bail!("falta a BIOS do PS2: coloque o arquivo de 4 MB (ex.: SCPH-70012.bin) numa das suas pastas de jogos e procure de novo");
        }
        if matches!(game.console, Console::Ps2 | Console::Psp) && !vulkan_ready() {
            bail!("o {} precisa do Vulkan (MoltenVK): rode scripts/macos-vulkan.sh e abra o jogo de novo", console_key(game.console));
        }
        let core = ensure_core(&data, game.console)?;
        if game.console == Console::Psp {
            ensure_psp_assets(&data)?;
        }
        let bin = runtime_bin();
        if !bin.exists() {
            bail!("não achei o arkan-run em {} (rode cargo build -p arkan-run)", bin.display());
        }
        // Traz os saves de outro computador antes de abrir.
        sync_now(hub);
        let mut cmd = Command::new(&bin);
        // o runtime sabe que foi aberto pelo hub: para reabrir o jogo, sai com EXIT_RESTART
        cmd.env("ARKAN_HUB", "1");
        cmd.arg("--core").arg(&core).arg("--rom").arg(&game.path).arg("--data").arg(&data);
        // nome dos saves, quando não é o do arquivo (EBOOT.PBP do PSP)
        let stem = Hub::save_stem(&game);
        if stem != Hub::file_stem(&game) {
            cmd.arg("--stem").arg(stem);
        }
        if resume {
            cmd.arg("--resume");
        }
        // aberto pelo app do Arkan: o jogo ocupa o lugar exato da janela dele
        if let Some(g) = app_window(&data) {
            cmd.arg("--window").arg(g);
        }
        cmd.spawn().with_context(|| format!("não foi possível abrir {}", bin.display()))
    })();
    let child = {
        let mut h = lock(hub);
        h.launching = false;
        match started {
            Ok(c) => {
                let pid = c.id();
                let child = Arc::new(Mutex::new(c));
                h.playing = Some(Playing { id: game.id.clone(), title: game.title.clone(), started: Instant::now(), pid, child: child.clone() });
                h.last_error = None;
                child
            }
            Err(e) => return Err(e),
        }
    };
    let hub = hub.clone();
    let id = game.id.clone();
    std::thread::spawn(move || {
        // try_wait em vez de wait: o "Forçar fechar" precisa do processo enquanto ele roda.
        let status = loop {
            match child.lock().unwrap_or_else(|e| e.into_inner()).try_wait() {
                Ok(Some(s)) => break Ok(s),
                Ok(None) => {}
                Err(e) => break Err(e),
            }
            std::thread::sleep(Duration::from_millis(250));
        };
        let restart = matches!(&status, Ok(s) if s.code() == Some(EXIT_RESTART));
        {
            let mut h = lock(&hub);
            if h.playing.as_ref().is_some_and(|p| p.id == id) {
                let p = h.playing.take().expect("conferido acima");
                let st = h.stats.entry(p.id).or_default();
                st.last = now();
                st.seconds += p.started.elapsed().as_secs();
                h.save();
            }
            match status {
                Ok(s) if !s.success() && s.code().is_some() && s.code() != Some(EXIT_RESTART) => h.set_error(format!("o jogo fechou com erro ({s})")),
                Err(e) => h.set_error(format!("o jogo fechou com erro: {e}")),
                _ => {}
            }
        }
        // O jogo pediu para reabrir (ex.: trocou a resolução do PS2 no menu): continua do
        // ponto que acabou de gravar.
        if restart {
            if let Err(e) = launch(&hub, &id, true) {
                lock(&hub).set_error(format!("não foi possível reabrir o jogo: {e:#}"));
            }
            return;
        }
        // Leva os saves novos para a pasta de sincronização.
        sync_now(&hub);
    });
    Ok(())
}

/// Saída do `arkan-run` pedindo para reabrir o jogo continuando do ponto gravado.
const EXIT_RESTART: i32 = 75;

/// "Forçar fechar": mata o processo do jogo (para quando o emulador trava). O que não foi
/// salvo desde o último save do jogo se perde.
/// Troca `<jogo>.auto.state` com `<jogo>.auto.prev.state` (sem o atual, só traz o anterior).
fn swap_resume(saves: &Path, stem: &str) -> std::io::Result<()> {
    let cur = saves.join(format!("{stem}.auto.state"));
    let prev = saves.join(format!("{stem}.auto.prev.state"));
    if !prev.exists() {
        return Err(std::io::Error::new(std::io::ErrorKind::NotFound, "não há ponto anterior"));
    }
    if !cur.exists() {
        return std::fs::rename(&prev, &cur);
    }
    let tmp = saves.join(format!(".{stem}.auto.swap"));
    std::fs::rename(&cur, &tmp)?;
    if let Err(e) = std::fs::rename(&prev, &cur) {
        let _ = std::fs::rename(&tmp, &cur);
        return Err(e);
    }
    std::fs::rename(&tmp, &prev)
}

fn force_close(hub: &Mutex<Hub>) -> Result<()> {
    let child = lock(hub).playing.as_ref().map(|p| p.child.clone()).context("nenhum jogo aberto")?;
    let res = child.lock().unwrap_or_else(|e| e.into_inner()).kill();
    res.context("não foi possível fechar o jogo")
}

// ---------------------------------------------------------------------------
// Pastas sugeridas
// ---------------------------------------------------------------------------

fn suggestions(added: &[PathBuf]) -> serde_json::Value {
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
            let label = p.strip_prefix(&home).map(|r| format!("~/{}", r.display())).unwrap_or_else(|_| p.display().to_string());
            serde_json::json!({"path": p, "label": label, "count": games.len(), "added": added.contains(&p),
                "titles": games.iter().take(4).map(|g| g.title.clone()).collect::<Vec<_>>()})
        })
        .collect();
    serde_json::json!(list)
}

// ---------------------------------------------------------------------------
// HTTP
// ---------------------------------------------------------------------------

struct Server_ {
    ui: PathBuf,
    port: u16,
    /// Segredo desta execução: só a página servida pelo hub o conhece.
    token: String,
}

type Resp = Response<std::io::Cursor<Vec<u8>>>;

fn json(v: serde_json::Value, code: u16) -> Resp {
    Response::from_data(serde_json::to_vec(&v).unwrap_or_default())
        .with_status_code(code)
        .with_header(Header::from_bytes("Content-Type", "application/json; charset=utf-8").unwrap())
        .with_header(Header::from_bytes("Cache-Control", "no-store").unwrap())
}

/// Pastas dentro de `path` para o navegador de pastas do hub (funciona com controle, ao
/// contrário do seletor do sistema). Sem `path`, começa na pasta pessoal. Também devolve
/// atalhos (pasta pessoal, Downloads, discos externos) e quantos arquivos de jogo a pasta tem
/// direto dentro dela, para a pessoa saber se chegou no lugar certo.
fn browse(path: &str) -> serde_json::Value {
    let home = dirs::home_dir().unwrap_or_else(|| PathBuf::from("/"));
    let dir = match path.strip_prefix("~") {
        _ if path.is_empty() => home.clone(),
        Some(r) => home.join(r.trim_start_matches(['/', '\\'])),
        None => PathBuf::from(path),
    };
    // o caminho de cada pasta vem pronto daqui: a página não monta caminho (a barra muda no Windows)
    let mut dirs_out: Vec<(String, PathBuf)> = Vec::new();
    let mut games = 0usize;
    if let Ok(rd) = std::fs::read_dir(&dir) {
        for e in rd.flatten() {
            let name = e.file_name().to_string_lossy().into_owned();
            // ocultas do Unix e as pastas do sistema na raiz dos discos do Windows
            if name.starts_with('.') || name.starts_with('$') || name == "System Volume Information" {
                continue;
            }
            let p = e.path();
            if p.is_dir() {
                // pacotes do Mac (.app etc.) são pastas, mas para a pessoa são arquivos
                if !(name.ends_with(".app") || name.ends_with(".photoslibrary") || name.ends_with(".bundle")) {
                    dirs_out.push((name, p));
                }
            } else if arkan_library::looks_like_game(&p) {
                games += 1;
            }
        }
    }
    dirs_out.sort_by_key(|(n, _)| n.to_lowercase());
    let mut places = vec![("Pasta pessoal".to_string(), home.clone())];
    // pelo `dirs`, que acha o nome certo em cada sistema (no Linux em português é "Área de Trabalho")
    for (label, p) in [("Downloads", dirs::download_dir()), ("Documentos", dirs::document_dir()), ("Mesa", dirs::desktop_dir())] {
        if let Some(p) = p.filter(|p| p.is_dir() && *p != home) {
            places.push((label.to_string(), p));
        }
    }
    // discos externos e pendrives (no Windows, cada letra de disco)
    if cfg!(windows) {
        for l in b'C'..=b'Z' {
            let p = PathBuf::from(format!("{}:\\", l as char));
            if p.is_dir() {
                places.push((format!("Disco {}:", l as char), p));
            }
        }
    } else {
        let mounts = if cfg!(target_os = "macos") { vec![PathBuf::from("/Volumes")] } else { vec![PathBuf::from("/media").join(whoami()), PathBuf::from("/run/media").join(whoami())] };
        for m in mounts {
            if let Ok(rd) = std::fs::read_dir(&m) {
                for e in rd.flatten() {
                    let p = e.path();
                    // no Mac, o disco do sistema também aparece em /Volumes (como link)
                    if p.is_dir() && !p.is_symlink() {
                        places.push((e.file_name().to_string_lossy().into_owned(), p));
                    }
                }
            }
        }
    }
    serde_json::json!({
        "path": dir,
        "parent": dir.parent(),
        "dirs": dirs_out.iter().map(|(n, p)| serde_json::json!({"name": n, "path": p})).collect::<Vec<_>>(),
        "games": games,
        "places": places.iter().map(|(l, p)| serde_json::json!({"label": l, "path": p})).collect::<Vec<_>>(),
    })
}

fn whoami() -> String {
    std::env::var("USER").unwrap_or_default()
}

/// Bateria lida no máximo a cada 30 s (o estado é pedido a cada 3 s; o `pmset` é um processo).
fn battery() -> Option<arkan_library::battery::Battery> {
    use std::sync::Mutex;
    use std::time::Instant;
    static LAST: Mutex<Option<(Instant, Option<arkan_library::battery::Battery>)>> = Mutex::new(None);
    let mut g = LAST.lock().unwrap_or_else(|e| e.into_inner());
    match *g {
        Some((at, b)) if at.elapsed() < Duration::from_secs(30) => b,
        _ => {
            let b = arkan_library::battery::read();
            *g = Some((Instant::now(), b));
            b
        }
    }
}

/// Repouso pelo controle (menu rápido do hub).
fn power(action: &str) -> Result<(), String> {
    use std::process::Command;
    let cmd: Option<Vec<&str>> = match action {
        "sleep" if cfg!(target_os = "macos") => Some(vec!["pmset", "sleepnow"]),
        // no Windows com hibernação ligada isto hiberna em vez de suspender; volta do mesmo jeito
        "sleep" if cfg!(windows) => Some(vec!["rundll32.exe", "powrprof.dll,SetSuspendState", "0,1,0"]),
        "sleep" => Some(vec!["systemctl", "suspend"]),
        _ => None,
    };
    let cmd = cmd.ok_or("ação desconhecida")?;
    Command::new(cmd[0]).args(&cmd[1..]).spawn().map(|_| ()).map_err(|e| format!("não deu para pôr em repouso: {e}"))
}

/// Abre o seletor de pastas do sistema. `Ok(None)` quando a pessoa cancela.
/// No Mac usa o `choose folder` do AppleScript; no Linux, zenity ou kdialog; no Windows, o
/// seletor do próprio Windows pelo PowerShell.
fn pick_folder() -> Result<Option<String>, String> {
    use std::process::Command;
    let prompt = "Escolha a pasta onde estão seus jogos";
    let tries: Vec<Command> = if cfg!(target_os = "macos") {
        let mut c = Command::new("osascript");
        c.args(["-e", &format!("POSIX path of (choose folder with prompt \"{prompt}\" default location (path to home folder))")]);
        vec![c]
    } else if cfg!(target_os = "linux") {
        let mut z = Command::new("zenity");
        z.args(["--file-selection", "--directory", &format!("--title={prompt}")]);
        let mut k = Command::new("kdialog");
        k.args(["--getexistingdirectory", "~", "--title", prompt]);
        vec![z, k]
    } else if cfg!(windows) {
        let mut c = Command::new("powershell");
        c.args([
            "-NoProfile",
            "-STA",
            "-Command",
            &format!(
                "[Console]::OutputEncoding=[Text.Encoding]::UTF8; Add-Type -AssemblyName System.Windows.Forms; \
                 $d=New-Object System.Windows.Forms.FolderBrowserDialog; $d.Description='{prompt}'; \
                 if($d.ShowDialog() -eq 'OK'){{ $d.SelectedPath }}"
            ),
        ]);
        // sem a janela preta do console piscando
        #[cfg(windows)]
        std::os::windows::process::CommandExt::creation_flags(&mut c, 0x0800_0000);
        vec![c]
    } else {
        vec![]
    };
    for mut c in tries {
        let Ok(out) = c.output() else { continue }; // programa não instalado: tenta o próximo
        let path = String::from_utf8_lossy(&out.stdout).trim().to_string();
        // "/" e "C:\" ficam como estão: são a raiz
        let path = if path.len() > 3 { path.trim_end_matches(['/', '\\']).to_string() } else { path };
        return Ok((out.status.success() && !path.is_empty()).then_some(path));
    }
    Err("este sistema não tem seletor de pastas; digite o caminho".into())
}

fn err(e: impl std::fmt::Display) -> Resp {
    json(serde_json::json!({"error": e.to_string()}), 400)
}

fn forbidden() -> Resp {
    json(serde_json::json!({"error": "pedido recusado"}), 403)
}

fn header<'a>(req: &'a Request, name: &str) -> Option<&'a str> {
    req.headers().iter().find(|h| h.field.as_str().as_str().eq_ignore_ascii_case(name)).map(|h| h.value.as_str())
}

/// Corpo JSON, com limite de tamanho (nenhum pedido legítimo passa de alguns KB).
fn body_json(req: &mut Request) -> serde_json::Value {
    let mut s = String::new();
    let _ = req.as_reader().take(256 * 1024).read_to_string(&mut s);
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

/// Arquivos da interface. O caminho só pode ter componentes normais (sem `..`, raiz, letra
/// de unidade ou `\`), e o arquivo final precisa estar dentro da pasta da interface.
fn serve_static(srv: &Server_, url: &str) -> Resp {
    let rel = url.split('?').next().unwrap_or("/").trim_start_matches('/');
    let rel = if rel.is_empty() { "index.html" } else { rel };
    let mut p = srv.ui.clone();
    for c in Path::new(rel).components() {
        match c {
            Component::Normal(part) if !part.to_string_lossy().contains(['\\', ':']) => p.push(part),
            _ => return err("caminho inválido"),
        }
    }
    let inside = |p: &Path| match (p.canonicalize(), srv.ui.canonicalize()) {
        (Ok(f), Ok(root)) => f.starts_with(root),
        _ => false,
    };
    let p = if p.is_file() && inside(&p) { p } else { srv.ui.join("index.html") };
    match std::fs::read(&p) {
        Ok(mut b) => {
            if p.file_name().is_some_and(|n| n == "index.html") {
                // o token vai na página: só ela consegue fazer POST
                let html = String::from_utf8_lossy(&b).replacen("</head>", &format!("<meta name=\"arkan-token\" content=\"{}\"></head>", srv.token), 1);
                b = html.into_bytes();
            }
            Response::from_data(b)
                .with_header(Header::from_bytes("Content-Type", content_type(&p)).unwrap())
                .with_header(Header::from_bytes("Cache-Control", "no-store").unwrap())
        }
        Err(_) => Response::from_string(format!(
            "Interface não encontrada em {}. Rode: cd apps/hub && npm install && npm run build",
            srv.ui.display()
        ))
        .with_status_code(500),
    }
}

/// O pedido veio da própria página do hub? `Host` local sempre (contra DNS rebinding); em
/// POST, também a origem do hub, o token desta execução e corpo JSON (contra CSRF).
fn allowed(srv: &Server_, req: &Request) -> bool {
    let hosts = [format!("127.0.0.1:{}", srv.port), format!("localhost:{}", srv.port)];
    if !header(req, "Host").is_some_and(|h| hosts.iter().any(|ok| ok == h)) {
        return false;
    }
    if *req.method() == Method::Get {
        return true;
    }
    let origin_ok = header(req, "Origin").is_some_and(|o| hosts.iter().any(|h| o == format!("http://{h}")));
    let token_ok = header(req, "X-Arkan-Token").is_some_and(|t| t == srv.token);
    let json_ok = header(req, "Content-Type").is_some_and(|c| c.starts_with("application/json"));
    origin_ok && token_ok && json_ok
}

fn handle(hub: &Arc<Mutex<Hub>>, srv: &Server_, mut req: Request) {
    if !allowed(srv, &req) {
        let _ = req.respond(forbidden());
        return;
    }
    let url = req.url().to_string();
    let path = url.split('?').next().unwrap_or("").to_string();
    let state = |hub: &Arc<Mutex<Hub>>| json(lock(hub).state_json(), 200);
    let resp = match (req.method().clone(), path.as_str()) {
        (Method::Get, "/api/state") => state(hub),
        (Method::Get, "/api/pad") => match covers::query_param(&url, "since").and_then(|v| v.parse().ok()) {
            Some(since) => json(pad::wait(since, Duration::from_secs(2)), 200),
            None => json(pad::snapshot(), 200),
        },
        (Method::Get, "/api/suggest") => {
            let added = lock(hub).config.folders.clone();
            json(suggestions(&added), 200)
        }
        (Method::Get, "/api/browse") => {
            let p = covers::query_param(&url, "path").unwrap_or_default();
            json(browse(&p), 200)
        }
        (Method::Post, "/api/power") => {
            let b = body_json(&mut req);
            match power(b["action"].as_str().unwrap_or("")) {
                Ok(()) => json(serde_json::json!({"ok": true}), 200),
                Err(e) => err(e),
            }
        }
        (Method::Post, "/api/pad-launch") => {
            let on = body_json(&mut req)["on"].as_bool().unwrap_or(false);
            let data = {
                let mut h = lock(hub);
                h.config.pad_launch = on;
                h.save();
                h.data.clone()
            };
            match watch::apply(on, &data, srv.port) {
                Ok(()) => json(lock(hub).state_json(), 200),
                Err(e) => {
                    let mut h = lock(hub);
                    h.config.pad_launch = false;
                    h.save();
                    err(e)
                }
            }
        }
        // volume do computador: null onde o sistema não deixa mudar (a página esconde)
        (Method::Get, "/api/sysvol") => json(serde_json::json!({"pct": arkan_library::sysvol::get()}), 200),
        (Method::Post, "/api/sysvol") => {
            let b = body_json(&mut req);
            match b["pct"].as_u64() {
                Some(v) if v <= 100 && arkan_library::sysvol::set(v as u8) => json(serde_json::json!({"pct": arkan_library::sysvol::get()}), 200),
                Some(v) if v <= 100 => err("não deu para mudar o volume do computador"),
                _ => err("volume inválido"),
            }
        }
        // macOS: abre "Controles de Videogame" nos Ajustes do Sistema, onde fica o atalho do
        // botão central que abre o app Jogos por cima do Arkan
        (Method::Post, "/api/pad-settings") => {
            if open_pad_settings() {
                json(serde_json::json!({"ok": true}), 200)
            } else {
                err("não deu para abrir os ajustes de controles")
            }
        }
        (Method::Get, "/api/free") => {
            let (data, lib): (PathBuf, Vec<(PathBuf, String)>) = {
                let h = lock(hub);
                (h.data.clone(), h.games.iter().map(|g| (g.path.clone(), g.id.clone())).collect())
            };
            let (list, online) = free::catalog();
            let games: Vec<_> = list
                .iter()
                .map(|e| {
                    let job = free::job(&e.id);
                    let dest = free::dest(&data, e);
                    // já na biblioteca: a página abre o jogo direto daqui
                    let game_id = lib.iter().find(|(p, _)| *p == dest).map(|(_, id)| id.clone());
                    serde_json::json!({
                        "id": e.id, "title": e.title, "console": e.console.to_uppercase(), "author": e.author,
                        "year": e.year, "license": e.license, "page": e.page, "size": e.size, "desc": e.desc,
                        "installed": dest.is_file(),
                        "game_id": game_id,
                        "progress": job.as_ref().filter(|j| !j.done && j.error.is_none()).map(|j| if j.total > 0 { (j.got as f64 / j.total as f64).min(1.0) } else { 0.0 }),
                        "error": job.and_then(|j| j.error),
                    })
                })
                .collect();
            json(serde_json::json!({ "online": online, "games": games }), 200)
        }
        (Method::Post, "/api/free") => {
            let b = body_json(&mut req);
            let id = b["id"].as_str().unwrap_or("");
            match free::catalog().0.into_iter().find(|e| e.id == id) {
                None => err("jogo não encontrado"),
                Some(e) => {
                    let data = lock(hub).data.clone();
                    let h2 = hub.clone();
                    free::start(data.clone(), e, move || {
                        // a pasta dos jogos livres entra na biblioteca na primeira vez
                        {
                            let mut h = lock(&h2);
                            let d = free::dir(&data);
                            if !h.config.folders.contains(&d) {
                                h.config.folders.push(d);
                                h.save();
                            }
                        }
                        rescan(&h2);
                    });
                    json(serde_json::json!({"ok": true}), 200)
                }
            }
        }
        (Method::Post, "/api/pick") => match pick_folder() {
            Ok(path) => json(serde_json::json!({ "path": path }), 200),
            Err(e) => err(e),
        },
        (Method::Get, "/api/cover") => {
            let q = |k| covers::query_param(&url, k).unwrap_or_default();
            let data = lock(hub).data.clone();
            match covers::get(&data, &q("repo"), &q("kind"), &q("name")) {
                Some(png) => Response::from_data(png)
                    .with_header(Header::from_bytes("Content-Type", "image/png").unwrap())
                    .with_header(Header::from_bytes("Cache-Control", "max-age=86400").unwrap()),
                None => json(serde_json::json!({"error": "sem capa"}), 404),
            }
        }
        (Method::Post, "/api/folders") => {
            let b = body_json(&mut req);
            let raw = b["path"].as_str().unwrap_or("").trim().to_string();
            let p = match raw.strip_prefix("~/") {
                Some(r) => dirs::home_dir().unwrap_or_default().join(r),
                None => PathBuf::from(&raw),
            };
            if raw.is_empty() || !p.is_absolute() || !p.is_dir() {
                err(format!("a pasta {raw} não existe"))
            } else if p.parent().is_none() {
                err("escolha uma pasta de jogos, não a raiz do disco")
            } else {
                let found = arkan_library::scan(std::slice::from_ref(&p));
                let before: Vec<String> = {
                    let mut h = lock(hub);
                    if !h.config.folders.contains(&p) {
                        h.config.folders.push(p.clone());
                    }
                    h.save();
                    h.games.iter().map(|g| g.id.clone()).collect()
                };
                rescan(hub);
                let new: Vec<_> = found.iter().filter(|g| !before.contains(&g.id)).map(|g| g.id.clone()).collect();
                json(serde_json::json!({"found": found.len(), "new": new, "state": lock(hub).state_json()}), 200)
            }
        }
        (Method::Post, "/api/folders/remove") => {
            let b = body_json(&mut req);
            let p = PathBuf::from(b["path"].as_str().unwrap_or(""));
            {
                let mut h = lock(hub);
                h.config.folders.retain(|f| f != &p);
                h.save();
            }
            rescan(hub);
            state(hub)
        }
        (Method::Post, "/api/setup") => {
            // a recomendação de tela foi aplicada ou dispensada: não pergunta de novo
            let mut h = lock(hub);
            h.config.setup_done = true;
            h.save();
            json(h.state_json(), 200)
        }
        (Method::Post, "/api/video") => {
            let b = body_json(&mut req);
            let h = lock(hub);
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
            if let Some(x) = b["sharp_3d"].as_bool() {
                v.sharp_3d = x;
            }
            // {"ps1_resolution" | "ps2_resolution" | "n64_resolution" | "psp_resolution": n}: no passo que o core aceita
            for (key, c) in [("ps2_resolution", Console::Ps2), ("ps1_resolution", Console::Ps1), ("n64_resolution", Console::N64), ("psp_resolution", Console::Psp)] {
                if let Some(x) = b[key].as_u64() {
                    v.set_resolution(c, x.min(16) as u32);
                }
            }
            // {"snes_filter" | "gba_filter": "pixel" | "smooth" | "crt" | "lcd"}: só os que servem no console
            for (key, c) in [("snes_filter", Console::Snes), ("gba_filter", Console::Gba)] {
                if let Some(f) = b.get(key).and_then(|x| serde_json::from_value::<arkan_library::Filter2d>(x.clone()).ok()) {
                    v.set_filter(c, f);
                }
            }
            if let Some(x) = b["gba_color"].as_bool() {
                v.gba_color = x;
            }
            if let Some(p) = b.get("postfx").and_then(|x| serde_json::from_value::<arkan_library::PostFx>(x.clone()).ok()) {
                v.postfx = p;
            }
            if let Some(x) = b["ps2_enhanced"].as_bool() {
                v.ps2_enhanced = x;
            }
            if let Some(x) = b["ps2_bios_intro"].as_bool() {
                v.ps2_bios_intro = x;
            }
            if let Some(x) = b["rumble"].as_bool() {
                v.rumble = x;
            }
            if let Some(x) = b["widescreen"].as_bool() {
                v.widescreen = x;
            }
            if let Some(x) = b["hub_fullscreen"].as_bool() {
                v.hub_fullscreen = x;
            }
            if let Some(x) = b["screensaver_min"].as_u64() {
                v.screensaver_min = x.min(60) as u32;
            }
            if let Some(x) = b["boot_intro"].as_bool() {
                v.boot_intro = x;
            }
            if let Some(x) = b["game_volume"].as_u64() {
                v.game_volume = x.min(100) as u8;
            }
            match v.save(&h.data) {
                Ok(()) => json(h.state_json(), 200),
                Err(e) => err(format!("não foi possível gravar os ajustes: {e}")),
            }
        }
        (Method::Post, "/api/game") => {
            // {"id", "resolution": n|null, "widescreen": bool|null, "compat": bool}: só os campos enviados mudam
            let b = body_json(&mut req);
            let h = lock(hub);
            match h.games.iter().find(|g| Some(g.id.as_str()) == b["id"].as_str()) {
                None => err("jogo não encontrado"),
                Some(g) => {
                    let stem = Hub::save_stem(g);
                    let mut gs = arkan_library::GameSettings::load(&h.data, &stem);
                    if let Some(v) = b.get("resolution") {
                        let c = g.console;
                        gs.resolution = v.as_u64().map(|r| arkan_library::game_settings::normalize_resolution(c, r.min(16) as u32));
                    }
                    if let Some(v) = b.get("widescreen") {
                        gs.widescreen = v.as_bool();
                    }
                    // ajuste automático: ligado é o normal (nada no arquivo)
                    if let Some(v) = b.get("compat").and_then(|v| v.as_bool()) {
                        gs.compat = (!v).then_some(false);
                    }
                    match gs.save(&h.data, &stem) {
                        Ok(()) => json(h.state_json(), 200),
                        Err(e) => err(format!("não foi possível gravar o ajuste do jogo: {e}")),
                    }
                }
            }
        }
        (Method::Post, "/api/resume/previous") => {
            // troca o ponto de "continuar" com o da sessão anterior (de novo desfaz)
            let b = body_json(&mut req);
            let h = lock(hub);
            match h.games.iter().find(|g| Some(g.id.as_str()) == b["id"].as_str()) {
                None => err("jogo não encontrado"),
                Some(g) if h.playing.as_ref().is_some_and(|p| p.id == g.id) => err("feche o jogo antes de trocar o ponto"),
                Some(g) => match swap_resume(&h.data.join("saves"), &Hub::save_stem(g)) {
                    Ok(()) => json(h.state_json(), 200),
                    Err(e) => err(format!("não foi possível trocar o ponto: {e}")),
                },
            }
        }
        (Method::Post, "/api/controls") => {
            let b = body_json(&mut req);
            let h = lock(hub);
            let c = if b["reset"].as_bool() == Some(true) {
                Ok(Controls::default())
            } else {
                serde_json::from_value::<Controls>(b).map(|mut c| {
                    c.normalize();
                    c
                })
            };
            match c {
                Ok(c) => match c.save(&h.data) {
                    Ok(()) => json(h.state_json(), 200),
                    Err(e) => err(format!("não foi possível gravar os controles: {e}")),
                },
                Err(e) => err(format!("controles inválidos: {e}")),
            }
        }
        (Method::Post, "/api/sync") => {
            // {"path": "..."} liga (e sincroniza na hora); {"path": null} desliga
            let b = body_json(&mut req);
            let raw = b["path"].as_str().map(|s| s.trim().to_string());
            let dir = raw.filter(|s| !s.is_empty()).map(|r| match r.strip_prefix("~/") {
                Some(rest) => dirs::home_dir().unwrap_or_default().join(rest),
                None => PathBuf::from(r),
            });
            match dir {
                Some(d) if !d.is_absolute() || !d.is_dir() => err(format!("a pasta {} não existe", d.display())),
                Some(d) if d.starts_with(&lock(hub).data) => err("escolha uma pasta fora dos dados do Arkan"),
                dir => {
                    {
                        let mut h = lock(hub);
                        h.config.sync_dir = dir;
                        h.sync = SyncStatus::default();
                        h.save();
                    }
                    sync_now(hub);
                    state(hub)
                }
            }
        }
        (Method::Post, "/api/sync/now") => {
            sync_now(hub);
            state(hub)
        }
        (Method::Get, "/api/achievements") => json(lock(hub).achievements_json(), 200),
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
                        let h = lock(hub);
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
            let h = lock(hub);
            arkan_cheevos::Account::remove(&h.data);
            json(h.state_json(), 200)
        }
        (Method::Post, "/api/library/clear") => {
            // Só esquece as pastas: arquivos, saves e tempo de jogo ficam no disco.
            {
                let mut h = lock(hub);
                h.config.folders.clear();
                h.save();
            }
            rescan(hub);
            state(hub)
        }
        (Method::Post, "/api/rescan") => {
            rescan(hub);
            state(hub)
        }
        (Method::Post, "/api/launch") => {
            let b = body_json(&mut req);
            let id = b["id"].as_str().unwrap_or("").to_string();
            let resume = b["resume"].as_bool().unwrap_or(false);
            match launch(hub, &id, resume) {
                Ok(()) => state(hub),
                Err(e) => {
                    lock(hub).set_error(format!("{e:#}"));
                    err(format!("{e:#}"))
                }
            }
        }
        (Method::Post, "/api/stop") => match force_close(hub) {
            Ok(()) => state(hub),
            Err(e) => err(format!("{e:#}")),
        },
        (Method::Get, _) if !path.starts_with("/api/") => serve_static(srv, &url),
        _ => json(serde_json::json!({"error": "rota desconhecida"}), 404),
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
/// O perfil do navegador fica na pasta de dados do Arkan (no /tmp compartilhado do Linux,
/// outro usuário da máquina poderia criá-lo antes).
fn open_ui(url: &str, data: &Path) {
    let app_browsers: Vec<String> = if cfg!(target_os = "macos") {
        vec!["/Applications/Google Chrome.app/Contents/MacOS/Google Chrome".into(), "/Applications/Chromium.app/Contents/MacOS/Chromium".into()]
    } else if cfg!(windows) {
        // no Windows o Chrome não fica no PATH; o Edge vem com o sistema
        let mut v = Vec::new();
        for var in ["ProgramFiles", "ProgramFiles(x86)", "LocalAppData"] {
            if let Some(base) = std::env::var_os(var).map(PathBuf::from) {
                v.push(base.join("Google/Chrome/Application/chrome.exe"));
                v.push(base.join("Microsoft/Edge/Application/msedge.exe"));
            }
        }
        // Chrome antes do Edge, como nos outros sistemas
        v.sort_by_key(|p| !p.to_string_lossy().contains("Chrome"));
        v.into_iter().filter(|p| p.is_file()).map(|p| p.to_string_lossy().into_owned()).collect()
    } else {
        ["google-chrome", "google-chrome-stable", "chromium", "chromium-browser", "microsoft-edge"].map(String::from).to_vec()
    };
    let profile = data.join("browser-window");
    // "abrir em tela cheia" (Ajustes › Sistema): a janela de app já nasce cheia, como no app do Mac
    let full = arkan_library::Video::load(data).hub_fullscreen;
    for b in &app_browsers {
        let mut c = Command::new(b);
        if full {
            c.arg("--start-fullscreen");
        }
        let ok = c
            .arg(format!("--app={url}"))
            .arg("--window-size=1280,760")
            // a música de fundo do hub começa sozinha, sem esperar um clique (é um app local)
            .arg("--autoplay-policy=no-user-gesture-required")
            .arg(format!("--user-data-dir={}", profile.display()))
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

/// Ajustes de controles do sistema. Só o macOS tem o atalho do botão central; nos outros, não há
/// o que abrir.
fn open_pad_settings() -> bool {
    #[cfg(target_os = "macos")]
    {
        Command::new("open").arg("x-apple.systempreferences:com.apple.Game-Controller-Settings.extension").spawn().is_ok()
    }
    #[cfg(not(target_os = "macos"))]
    {
        false
    }
}

/// 128 bits aleatórios em hexadecimal (as chaves do `RandomState` vêm do sistema).
/// Processador/GPU, para a recomendação de resolução ("Apple M1 Pro"). Vazio se não souber.
fn chip_name() -> String {
    static CHIP: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    CHIP.get_or_init(|| {
        #[cfg(target_os = "macos")]
        {
            let out = Command::new("sysctl").args(["-n", "machdep.cpu.brand_string"]).output();
            out.ok().map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string()).unwrap_or_default()
        }
        #[cfg(not(target_os = "macos"))]
        {
            std::fs::read_to_string("/proc/cpuinfo")
                .ok()
                .and_then(|s| s.lines().find(|l| l.starts_with("model name")).and_then(|l| l.split_once(':')).map(|(_, v)| v.trim().to_string()))
                .unwrap_or_default()
        }
    })
    .clone()
}

fn random_token() -> String {
    use std::hash::{BuildHasher, Hasher};
    let part = |salt: u64| {
        let mut h = std::collections::hash_map::RandomState::new().build_hasher();
        h.write_u64(salt ^ now());
        h.write_u32(std::process::id());
        h.finish()
    };
    format!("{:016x}{:016x}", part(1), part(2))
}

fn main() -> Result<()> {
    let mut a = pico_args::Arguments::from_env();
    if a.contains(["-h", "--help"]) {
        print!("{HELP}");
        return Ok(());
    }
    let port: u16 = a.opt_value_from_str("--port")?.unwrap_or(7878);
    let no_open = a.contains("--no-open");
    let token: Option<String> = a.opt_value_from_str("--token")?;
    let ui: PathBuf = a.opt_value_from_str("--ui")?.unwrap_or_else(find_ui);
    let data: PathBuf = a
        .opt_value_from_str("--data")?
        .unwrap_or_else(|| dirs::data_dir().unwrap_or_else(|| PathBuf::from(".")).join("arkan"));
    std::fs::create_dir_all(&data)?;

    let hub = Arc::new(Mutex::new(Hub::load(data.clone())));
    // o caminho do arkan-watch muda quando o app é atualizado ou movido: registra de novo
    if lock(&hub).config.pad_launch {
        if let Err(e) = watch::apply(true, &data, port) {
            eprintln!("{e}");
        }
    }
    pad::spawn(arkan_library::controls::gamesir_addresses(&data));
    std::thread::Builder::new().name("cheevos-offline".into()).spawn({
        let hub = hub.clone();
        move || send_offline_cheevos(hub)
    })?;
    std::thread::spawn({
        let hub = hub.clone();
        move || {
            rescan(&hub);
            lock(&hub).scanning = false;
            sync_now(&hub);
            watch_folders(hub)
        }
    });
    // Aberto pelo app (janela própria): se o app sumir, o hub sai junto, mas só depois que o
    // jogo em andamento fechar (o tempo de jogo é anotado quando ele termina).
    #[cfg(unix)]
    if std::env::var_os("ARKAN_APP").is_some() {
        let hub = hub.clone();
        let parent = std::os::unix::process::parent_id();
        std::thread::spawn(move || loop {
            std::thread::sleep(Duration::from_secs(2));
            if std::os::unix::process::parent_id() != parent {
                let h = lock(&hub);
                if h.playing.is_none() && !h.launching {
                    std::process::exit(0);
                }
            }
        });
    }
    let server = Server::http(("127.0.0.1", port)).map_err(|e| anyhow::anyhow!("porta {port} ocupada? {e}"))?;
    let srv = Arc::new(Server_ { ui, port, token: token.unwrap_or_else(random_token) });
    let url = format!("http://127.0.0.1:{port}/");
    println!("Arkan · {url}");
    println!("dados em {}", data.display());
    println!("interface em {}", srv.ui.display());
    if !no_open {
        open_ui(&url, &data);
    }
    for req in server.incoming_requests() {
        let hub = hub.clone();
        let srv = srv.clone();
        // Escanear pastas e baixar capas pode demorar: cada pedido roda na sua própria thread.
        std::thread::spawn(move || handle(&hub, &srv, req));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn swap_resume_trades_and_undoes() {
        let dir = std::env::temp_dir().join(format!("arkan-swap-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let (cur, prev) = (dir.join("J.auto.state"), dir.join("J.auto.prev.state"));
        assert!(swap_resume(&dir, "J").is_err());
        std::fs::write(&cur, "novo").unwrap();
        std::fs::write(&prev, "velho").unwrap();
        swap_resume(&dir, "J").unwrap();
        assert_eq!((std::fs::read_to_string(&cur).unwrap(), std::fs::read_to_string(&prev).unwrap()), ("velho".into(), "novo".into()));
        swap_resume(&dir, "J").unwrap();
        assert_eq!(std::fs::read_to_string(&cur).unwrap(), "novo");
        // sem o atual: só traz o anterior
        std::fs::remove_file(&cur).unwrap();
        swap_resume(&dir, "J").unwrap();
        assert!(cur.exists() && !prev.exists());
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 1);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
