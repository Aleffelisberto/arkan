//! A janela do app no macOS (tao + wry + muda).

use muda::{accelerator::Accelerator, Menu, MenuEvent, MenuItem, PredefinedMenuItem, Submenu};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};
use tao::dpi::{LogicalPosition, LogicalSize};
use tao::event::{Event, WindowEvent};
use tao::event_loop::{ControlFlow, EventLoopBuilder, EventLoopProxy};
use tao::window::{Window, WindowBuilder};
use wry::WebViewBuilder;

/// Porta do hub; `ARKAN_PORT` troca (testes ao lado do hub de desenvolvimento).
fn port() -> u16 {
    std::env::var("ARKAN_PORT").ok().and_then(|p| p.parse().ok()).unwrap_or(7878)
}

#[derive(Debug)]
enum UserEvent {
    /// Um jogo abriu (com o pid do processo dele) ou fechou (None).
    Playing(Option<i32>),
    /// Periódico: botões do controle e janela do jogo na frente.
    Tick,
    Menu(muda::MenuId),
    /// A interface pediu para entrar ou sair da tela cheia (atalho do controle).
    ToggleFullscreen,
    /// A interface pediu para fechar o Arkan (menu rápido do controle).
    Quit,
}

/// Pasta de dados; `ARKAN_DATA` aponta para outra (testes com dados separados).
fn data_dir() -> PathBuf {
    if let Some(d) = std::env::var_os("ARKAN_DATA") {
        return PathBuf::from(d);
    }
    dirs::data_dir().unwrap_or_else(|| PathBuf::from(".")).join("arkan")
}

fn api(path: &str) -> String {
    format!("http://127.0.0.1:{}{path}", port())
}

fn agent() -> ureq::Agent {
    ureq::AgentBuilder::new().timeout(Duration::from_millis(1500)).build()
}

fn hub_alive(a: &ureq::Agent) -> bool {
    a.get(&api("/api/state")).call().is_ok()
}

/// Interface compilada dentro do `.app`; fora dele, o hub acha `apps/hub/dist` sozinho.
fn bundled_ui() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    let ui = exe.parent()?.join("../Resources/ui");
    ui.join("index.html").exists().then_some(ui)
}

/// Sobe o hub, se ainda não houver um na porta. Devolve o processo, se fomos nós.
fn start_hub(data: &Path) -> Result<Option<Child>, String> {
    let a = agent();
    if hub_alive(&a) {
        return Ok(None);
    }
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let bin = exe.with_file_name(if cfg!(windows) { "arkan-hub.exe" } else { "arkan-hub" });
    let logs = data.join("logs");
    let _ = std::fs::create_dir_all(&logs);
    let log = std::fs::OpenOptions::new().create(true).append(true).open(logs.join("hub.log")).map_err(|e| e.to_string())?;
    let mut cmd = Command::new(&bin);
    // ARKAN_APP: o hub passa a posição desta janela para o jogo (`--window`)
    cmd.arg("--no-open").arg("--port").arg(port().to_string()).arg("--data").arg(data).env("ARKAN_APP", "1");
    if let Some(ui) = bundled_ui() {
        cmd.arg("--ui").arg(ui);
    }
    // O .app leva o próprio MoltenVK: o loader do Vulkan usa só ele, sem depender do Homebrew.
    if let Some(icd) = exe.parent().map(|d| d.join("../Resources/vulkan/icd.d/MoltenVK_icd.json")).filter(|p| p.exists()) {
        cmd.env("VK_DRIVER_FILES", &icd).env("VK_ICD_FILENAMES", &icd);
    }
    cmd.stdout(Stdio::from(log.try_clone().map_err(|e| e.to_string())?)).stderr(Stdio::from(log));
    let child = cmd.spawn().map_err(|e| format!("não foi possível abrir {}: {e}", bin.display()))?;
    let t0 = Instant::now();
    while t0.elapsed() < Duration::from_secs(15) {
        if hub_alive(&a) {
            return Ok(Some(child));
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    Err("o hub do Arkan não respondeu".into())
}

/// Encerra o hub com SIGTERM (ele grava o que precisa e sai).
fn stop_hub(child: &mut Child) {
    #[cfg(unix)]
    {
        let _ = Command::new("kill").arg("-TERM").arg(child.id().to_string()).status();
        let t0 = Instant::now();
        while t0.elapsed() < Duration::from_secs(3) {
            if child.try_wait().ok().flatten().is_some() {
                return;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
    }
    let _ = child.kill();
    let _ = child.wait();
}

/// Posição e tamanho da área de conteúdo (sem a barra de título), em pontos. É o que o jogo usa
/// para cobrir exatamente o hub, e o que o tao e o winit esperam em `with_position`.
/// Grava só se mudou (`last` guarda o último conteúdo gravado).
fn save_geometry(data: &Path, w: &Window, last: &mut String) {
    if w.is_minimized() || !w.is_visible() {
        return;
    }
    let s = w.scale_factor();
    let (Ok(inner), size) = (w.inner_position(), w.inner_size()) else { return };
    let inner: LogicalPosition<f64> = inner.to_logical(s);
    let size: LogicalSize<f64> = size.to_logical(s);
    // tela cheia: o jogo também abre em tela cheia, no mesmo monitor
    let fs = w.fullscreen().is_some();
    let v = serde_json::json!({"x": inner.x, "y": inner.y, "w": size.width, "h": size.height, "fs": fs}).to_string();
    if *last != v {
        let _ = std::fs::write(data.join("window.json"), &v);
        *last = v;
    }
}

/// `hub_fullscreen` do `video.json` (ligado se o arquivo ou o campo não existir).
fn hub_fullscreen(data: &Path) -> bool {
    std::fs::read(data.join("video.json"))
        .ok()
        .and_then(|b| serde_json::from_slice::<serde_json::Value>(&b).ok())
        .and_then(|v| v["hub_fullscreen"].as_bool())
        .unwrap_or(true)
}

/// Última posição e tamanho, para abrir onde estava.
fn load_geometry(data: &Path) -> Option<(LogicalPosition<f64>, LogicalSize<f64>)> {
    let v: serde_json::Value = serde_json::from_slice(&std::fs::read(data.join("window.json")).ok()?).ok()?;
    let n = |k: &str| v[k].as_f64();
    let (x, y, w, h) = (n("x")?, n("y")?, n("w")?, n("h")?);
    (w >= 640.0 && h >= 400.0).then(|| (LogicalPosition::new(x, y), LogicalSize::new(w, h)))
}

/// Acompanha o hub: avisa quando um jogo abre ou fecha.
fn watch_playing(proxy: EventLoopProxy<UserEvent>) {
    std::thread::spawn(move || {
        let a = agent();
        let mut last: Option<i32> = None;
        loop {
            if let Ok(r) = a.get(&api("/api/state")).call() {
                if let Ok(v) = r.into_string().map(|b| serde_json::from_str::<serde_json::Value>(&b)).unwrap_or(Ok(serde_json::Value::Null)) {
                    let p = &v["playing"];
                    // pid 0 se o hub for antigo e não mandar: ainda conta como "jogando"
                    let playing = (!p.is_null()).then(|| p["pid"].as_i64().unwrap_or(0) as i32);
                    if playing != last {
                        last = playing;
                        if proxy.send_event(UserEvent::Playing(playing)).is_err() {
                            return;
                        }
                    }
                }
            }
            if proxy.send_event(UserEvent::Tick).is_err() {
                return;
            }
            // jogando, mais rápido: voltar ao Arkan pelo Dock ou Cmd+Tab traz o jogo logo
            std::thread::sleep(Duration::from_millis(if last.is_some() { 150 } else { 400 }));
        }
    });
}

/// O Arkan está ativo (o usuário voltou para ele pelo Dock ou pelo Cmd+Tab).
fn app_active() -> bool {
    objc2_app_kit::NSRunningApplication::currentApplication().isActive()
}

/// Traz a janela do jogo (outro processo) para a frente.
fn activate(pid: i32) {
    use objc2_app_kit::{NSApplicationActivationOptions, NSRunningApplication};
    if let Some(app) = NSRunningApplication::runningApplicationWithProcessIdentifier(pid) {
        app.activateWithOptions(NSApplicationActivationOptions::ActivateAllWindows);
    }
}

fn alert(msg: &str) {
    eprintln!("{msg}");
    #[cfg(target_os = "macos")]
    {
        let script = format!("display alert \"Arkan\" message \"{}\"", msg.replace('"', "'"));
        let _ = Command::new("osascript").arg("-e").arg(script).status();
    }
}

pub fn main() {
    let data = data_dir();
    let _ = std::fs::create_dir_all(&data);
    let mut hub = match start_hub(&data) {
        Ok(h) => h,
        Err(e) => {
            alert(&e);
            std::process::exit(1);
        }
    };

    let event_loop = EventLoopBuilder::<UserEvent>::with_user_event().build();
    let proxy = event_loop.create_proxy();

    // barra de menus do macOS: sem ela, Cmd+Q, copiar e colar não funcionam
    let menu = Menu::new();
    let quit = MenuItem::new("Sair do Arkan", true, Some("CmdOrCtrl+Q".parse::<Accelerator>().expect("atalho válido")));
    let reload = MenuItem::new("Recarregar", true, Some("CmdOrCtrl+R".parse::<Accelerator>().expect("atalho válido")));
    let app_menu = Submenu::new("Arkan", true);
    let _ = app_menu.append_items(&[
        &PredefinedMenuItem::about(Some("Sobre o Arkan"), None),
        &PredefinedMenuItem::separator(),
        &PredefinedMenuItem::hide(Some("Ocultar o Arkan")),
        &PredefinedMenuItem::hide_others(Some("Ocultar os outros")),
        &PredefinedMenuItem::separator(),
        &quit,
    ]);
    let edit = Submenu::new("Editar", true);
    let _ = edit.append_items(&[
        &PredefinedMenuItem::undo(Some("Desfazer")),
        &PredefinedMenuItem::redo(Some("Refazer")),
        &PredefinedMenuItem::separator(),
        &PredefinedMenuItem::cut(Some("Recortar")),
        &PredefinedMenuItem::copy(Some("Copiar")),
        &PredefinedMenuItem::paste(Some("Colar")),
        &PredefinedMenuItem::select_all(Some("Selecionar tudo")),
    ]);
    let win_menu = Submenu::new("Janela", true);
    let _ = win_menu.append_items(&[
        &PredefinedMenuItem::minimize(Some("Minimizar")),
        &PredefinedMenuItem::fullscreen(Some("Tela cheia")),
        &PredefinedMenuItem::separator(),
        &reload,
    ]);
    let _ = menu.append_items(&[&app_menu, &edit, &win_menu]);
    #[cfg(target_os = "macos")]
    menu.init_for_nsapp();
    {
        let proxy = std::sync::Mutex::new(proxy.clone());
        MenuEvent::set_event_handler(Some(std::sync::Arc::new(move |e: MenuEvent| {
            if let Ok(p) = proxy.lock() {
                let _ = p.send_event(UserEvent::Menu(e.id));
            }
        })));
    }

    let mut wb = WindowBuilder::new()
        .with_title("Arkan")
        .with_min_inner_size(LogicalSize::new(960.0, 540.0))
        .with_inner_size(LogicalSize::new(1280.0, 720.0));
    if let Some((pos, size)) = load_geometry(&data) {
        wb = wb.with_position(pos).with_inner_size(size);
    }
    let window = match wb.build(&event_loop) {
        Ok(w) => w,
        Err(e) => {
            alert(&format!("não foi possível abrir a janela: {e}"));
            if let Some(h) = hub.as_mut() {
                stop_hub(h);
            }
            std::process::exit(1);
        }
    };
    let webview = WebViewBuilder::new()
        .with_url(api("/"))
        .with_autoplay(true)
        .with_background_color((0, 0, 0, 255))
        // a página não tem como pôr a janela nativa em tela cheia: pede por aqui
        .with_ipc_handler({
            let proxy = proxy.clone();
            move |req: wry::http::Request<String>| {
                match req.body().as_str() {
                    "fullscreen" => drop(proxy.send_event(UserEvent::ToggleFullscreen)),
                    "quit" => drop(proxy.send_event(UserEvent::Quit)),
                    _ => {}
                }
            }
        })
        // links para fora (ex.: o site do RetroAchievements) abrem no navegador
        .with_navigation_handler(|url: String| {
            let local = url.starts_with(&api("/")) || url == "about:blank";
            if !local {
                let _ = Command::new(if cfg!(target_os = "macos") { "open" } else { "xdg-open" }).arg(&url).spawn();
            }
            local
        })
        .build(&window);
    let webview = match webview {
        Ok(w) => w,
        Err(e) => {
            alert(&format!("não foi possível abrir a interface: {e}"));
            if let Some(h) = hub.as_mut() {
                stop_hub(h);
            }
            std::process::exit(1);
        }
    };
    // modo console: abre em tela cheia (Ajustes › Vídeo › "Arkan em tela cheia")
    if hub_fullscreen(&data) {
        window.set_fullscreen(Some(tao::window::Fullscreen::Borderless(None)));
    }
    let mut geom = String::new();
    save_geometry(&data, &window, &mut geom);
    watch_playing(proxy);

    let (quit_id, reload_id) = (quit.id().clone(), reload.id().clone());
    let mut playing = false;
    let mut game_pid: Option<i32> = None;
    let mut next_claim = Instant::now();
    let mut last_power: Vec<serde_json::Value> = Vec::new();
    event_loop.run(move |event, _, flow| {
        *flow = ControlFlow::Wait;
        let mut exit = false;
        match event {
            Event::WindowEvent { event: WindowEvent::CloseRequested, .. } => exit = true,
            Event::WindowEvent { event: WindowEvent::Moved(_) | WindowEvent::Resized(_), .. } if !playing => {
                save_geometry(&data, &window, &mut geom)
            }
            // o jogo abriu por cima e ficou com o foco: a janela do app sai da frente
            // Em tela cheia a janela fica: escondê-la desmontaria o espaço (Space) da tela cheia,
            // onde o jogo abriu por cima, e o macOS deslizaria para a mesa.
            Event::WindowEvent { event: WindowEvent::Focused(false), .. } if playing && window.fullscreen().is_none() => window.set_visible(false),
            Event::UserEvent(UserEvent::Playing(pid)) => {
                let p = pid.is_some();
                playing = p;
                game_pid = pid.filter(|&n| n > 0);
                if p && !window.is_focused() && window.fullscreen().is_none() {
                    // o jogo já pegou o foco antes do aviso chegar
                    window.set_visible(false);
                } else if !p {
                    window.set_visible(true);
                    window.set_focus();
                }
            }
            Event::UserEvent(UserEvent::Tick) => {
                // nem toda mudança de janela gera evento (tela cheia, monitor trocado, Spaces):
                // conferida sempre, o jogo abre do jeito que o hub está agora
                if !playing {
                    save_geometry(&data, &window, &mut geom);
                }
                // o Home do controle fica com o Arkan, não abre a Central de Controle
                if Instant::now() >= next_claim {
                    next_claim = Instant::now() + Duration::from_secs(2);
                    arkan_pad::claim_system_buttons();
                    // carga dos controles pelo GameController: o hub não consegue ler sozinho (não
                    // é um app com janela); vai direto para a página, que junta com a do hub.
                    // Mandada sempre: se a página recarregou, recebe de novo em 2 s
                    let p: Vec<_> = arkan_pad::system_power()
                        .into_iter()
                        .map(|(n, p)| serde_json::json!({ "name": arkan_pad::short_name(&n), "pct": p.pct, "plugged": p.plugged }))
                        .collect();
                    if !p.is_empty() || !last_power.is_empty() {
                        let _ = webview.evaluate_script(&format!("window.arkanPadPower?.({})", serde_json::Value::Array(p.clone())));
                    }
                    last_power = p;
                }
                // jogando, a janela do app está escondida (ou, em tela cheia, atrás do jogo):
                // quem volta para o Arkan quer o jogo
                if let Some(pid) = game_pid {
                    if (!window.is_visible() || window.fullscreen().is_some()) && app_active() {
                        activate(pid);
                    }
                }
            }
            Event::UserEvent(UserEvent::ToggleFullscreen) if !playing => {
                let fs = window.fullscreen().is_some();
                window.set_fullscreen((!fs).then_some(tao::window::Fullscreen::Borderless(None)));
            }
            Event::UserEvent(UserEvent::Menu(id)) if id == quit_id => exit = true,
            Event::UserEvent(UserEvent::Quit) => exit = true,
            Event::UserEvent(UserEvent::Menu(id)) if id == reload_id => {
                let _ = webview.load_url(&api("/"));
            }
            _ => {}
        }
        if exit {
            save_geometry(&data, &window, &mut geom);
            if let Some(h) = hub.as_mut() {
                stop_hub(h);
            }
            *flow = ControlFlow::Exit;
        }
    });
}
