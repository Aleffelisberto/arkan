//! App do Arkan: uma janela nativa com a interface do hub dentro (WebView do sistema),
//! sem navegador.
//!
//! - Sobe o `arkan-hub` (que fica ao lado deste executável) com `--no-open` e o
//!   encerra ao sair. Se já houver um hub na porta, usa esse.
//! - Grava a posição e o tamanho da janela em `<dados>/window.json`; o hub passa isso
//!   ao jogo (`--window`), que abre exatamente por cima. Enquanto o jogo roda, a
//!   janela do app some; quando o jogo fecha, ela volta no mesmo lugar.
//! - No `.app` (scripts/macos-app.sh), a interface fica em `Contents/Resources/ui`.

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
    /// Um jogo abriu (true) ou fechou (false).
    Playing(bool),
    Menu(muda::MenuId),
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
fn save_geometry(data: &Path, w: &Window) {
    if w.is_minimized() || !w.is_visible() {
        return;
    }
    let s = w.scale_factor();
    let (Ok(inner), size) = (w.inner_position(), w.inner_size()) else { return };
    let inner: LogicalPosition<f64> = inner.to_logical(s);
    let size: LogicalSize<f64> = size.to_logical(s);
    let v = serde_json::json!({"x": inner.x, "y": inner.y, "w": size.width, "h": size.height});
    let _ = std::fs::write(data.join("window.json"), v.to_string());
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
        let mut last = false;
        loop {
            if let Ok(r) = a.get(&api("/api/state")).call() {
                if let Ok(v) = r.into_string().map(|b| serde_json::from_str::<serde_json::Value>(&b)).unwrap_or(Ok(serde_json::Value::Null)) {
                    let playing = !v["playing"].is_null();
                    if playing != last {
                        last = playing;
                        if proxy.send_event(UserEvent::Playing(playing)).is_err() {
                            return;
                        }
                    }
                }
            }
            std::thread::sleep(Duration::from_millis(400));
        }
    });
}

fn alert(msg: &str) {
    eprintln!("{msg}");
    #[cfg(target_os = "macos")]
    {
        let script = format!("display alert \"Arkan\" message \"{}\"", msg.replace('"', "'"));
        let _ = Command::new("osascript").arg("-e").arg(script).status();
    }
}

fn main() {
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
    save_geometry(&data, &window);
    watch_playing(proxy);

    let (quit_id, reload_id) = (quit.id().clone(), reload.id().clone());
    let mut playing = false;
    event_loop.run(move |event, _, flow| {
        *flow = ControlFlow::Wait;
        let mut exit = false;
        match event {
            Event::WindowEvent { event: WindowEvent::CloseRequested, .. } => exit = true,
            Event::WindowEvent { event: WindowEvent::Moved(_) | WindowEvent::Resized(_), .. } if !playing => {
                save_geometry(&data, &window)
            }
            // o jogo abriu por cima e ficou com o foco: a janela do app sai da frente
            Event::WindowEvent { event: WindowEvent::Focused(false), .. } if playing => window.set_visible(false),
            Event::UserEvent(UserEvent::Playing(p)) => {
                playing = p;
                if p && !window.is_focused() {
                    // o jogo já pegou o foco antes do aviso chegar
                    window.set_visible(false);
                } else if !p {
                    window.set_visible(true);
                    window.set_focus();
                }
            }
            Event::UserEvent(UserEvent::Menu(id)) if id == quit_id => exit = true,
            Event::UserEvent(UserEvent::Menu(id)) if id == reload_id => {
                let _ = webview.load_url(&api("/"));
            }
            _ => {}
        }
        if exit {
            save_geometry(&data, &window);
            if let Some(h) = hub.as_mut() {
                stop_hub(h);
            }
            *flow = ControlFlow::Exit;
        }
    });
}
