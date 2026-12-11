//! arkan-run: prova de conceito do runtime de jogo do Arkan.
//!
//! Roda um core libretro numa janela nativa, sem webview: é a peça que o hub
//! (Tauri) vai abrir quando o usuário apertar "Jogar".

mod audio;
mod input;
mod video;

use anyhow::{Context, Result};
use arkan_libretro::{Core, Dirs};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};
use winit::application::ApplicationHandler;
use winit::dpi::LogicalSize;
use winit::event::{ElementState, KeyEvent, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop};
use winit::keyboard::{KeyCode, PhysicalKey};
use winit::window::{Fullscreen, Window, WindowId};

const HELP: &str = "\
arkan-run: roda um jogo com um core libretro

USO:
  arkan-run --core <core> --rom <jogo> [opções]
  arkan-run --core <core> --probe

OPÇÕES:
  --core <arquivo>    core libretro (.dylib / .so / .dll)
  --rom <arquivo>     jogo a carregar
  --data <pasta>      pasta de dados (BIOS, saves, states) [padrão: arkan-data]
  --scale <n>         tamanho inicial da janela em múltiplos da resolução [padrão: 3]
  --probe             só mostra nome, versão e extensões do core
  --headless <n>      roda n frames sem janela e testa save state (diagnóstico)

TECLAS:
  setas  direcional     Z  B     X  A     A  Y     S  X
  Q / W  L / R          Enter  Start      Backspace  Select
  F2  salvar estado     F4  carregar estado
  F3  scanlines         F5  reset         F11  tela cheia     Esc  sair
";

struct Args {
    core: PathBuf,
    rom: Option<PathBuf>,
    data: PathBuf,
    scale: u32,
    probe: bool,
    headless: Option<u32>,
}

fn parse_args() -> Result<Args> {
    let mut a = pico_args::Arguments::from_env();
    if a.contains(["-h", "--help"]) {
        print!("{HELP}");
        std::process::exit(0);
    }
    let args = Args {
        probe: a.contains("--probe"),
        core: a.value_from_os_str("--core", |s| Ok::<_, std::convert::Infallible>(PathBuf::from(s)))?,
        rom: a.opt_value_from_os_str("--rom", |s| Ok::<_, std::convert::Infallible>(PathBuf::from(s)))?,
        data: a
            .opt_value_from_os_str("--data", |s| Ok::<_, std::convert::Infallible>(PathBuf::from(s)))?
            .unwrap_or_else(|| PathBuf::from("arkan-data")),
        scale: a.opt_value_from_str("--scale")?.unwrap_or(3),
        headless: a.opt_value_from_str("--headless")?,
    };
    let rest = a.finish();
    if !rest.is_empty() {
        anyhow::bail!("argumentos desconhecidos: {rest:?}\n\n{HELP}");
    }
    Ok(args)
}

fn main() -> Result<()> {
    let args = parse_args()?;
    let dirs = Dirs { system: args.data.join("system"), saves: args.data.join("saves") };

    if args.probe {
        let info = Core::probe(&args.core, &dirs).context("não foi possível abrir o core")?;
        println!("core: {} {}", info.name, info.version);
        println!("extensões: {}", info.extensions.join(", "));
        println!("precisa do caminho do arquivo: {}", info.need_fullpath);
        return Ok(());
    }

    let rom = args.rom.clone().context("faltou --rom (veja --help)")?;
    let core = Core::load(&args.core, &rom, &dirs).context("não foi possível carregar o jogo")?;
    let stem = rom.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_else(|| "jogo".into());
    let av = core.av();
    println!(
        "{} {} · {}x{} · {:.3} fps · {:.0} Hz",
        core.info().name,
        core.info().version,
        av.geometry.base_width,
        av.geometry.base_height,
        av.timing.fps,
        av.timing.sample_rate
    );

    if let Some(frames) = args.headless {
        return headless(core, frames, &dirs.saves.join(format!("{stem}.ppm")));
    }

    let mut app = App::new(core, stem, dirs, args.scale);
    app.load_sram();
    let event_loop = EventLoop::new()?;
    event_loop.run_app(&mut app)?;
    Ok(())
}

/// Roda sem janela: útil para testar um core/jogo e o ciclo de save state em CI.
fn headless(mut core: Core, frames: u32, ppm: &Path) -> Result<()> {
    let mut audio = Vec::new();
    for _ in 0..frames {
        core.run_frame([0, 0]);
        core.drain_audio(&mut audio);
    }
    let state = core.save_state()?;
    for _ in 0..30 {
        core.run_frame([0, 0]);
    }
    core.load_state(&state)?;
    let mut saved = false;
    core.with_new_frame(|_| {});
    core.run_frame([0, 0]);
    core.with_new_frame(|f| {
        let mut out = format!("P6\n{} {}\n255\n", f.width, f.height).into_bytes();
        out.extend(f.rgba.chunks_exact(4).flat_map(|p| [p[0], p[1], p[2]]));
        saved = std::fs::write(ppm, out).is_ok();
    });
    println!(
        "ok: {frames} frames, {} amostras de áudio, save state de {} KB{}",
        audio.len() / 2,
        state.len() / 1024,
        if saved { format!(", último frame em {}", ppm.display()) } else { String::new() }
    );
    Ok(())
}

struct App {
    core: Core,
    stem: String,
    dirs: Dirs,
    scale: u32,
    window: Option<Arc<Window>>,
    renderer: Option<video::Renderer>,
    audio: audio::Audio,
    input: input::Input,
    audio_buf: Vec<i16>,
    frame_dt: Duration,
    next_frame: Instant,
    scanlines: bool,
}

impl App {
    fn new(core: Core, stem: String, dirs: Dirs, scale: u32) -> Self {
        let av = core.av();
        Self {
            audio: audio::Audio::new(av.timing.sample_rate),
            input: input::Input::new(),
            frame_dt: Duration::from_secs_f64(1.0 / av.timing.fps.max(1.0)),
            next_frame: Instant::now(),
            audio_buf: Vec::with_capacity(4096),
            window: None,
            renderer: None,
            scanlines: false,
            core,
            stem,
            dirs,
            scale,
        }
    }

    fn state_path(&self) -> PathBuf {
        self.dirs.saves.join(format!("{}.state1", self.stem))
    }

    fn sram_path(&self) -> PathBuf {
        self.dirs.saves.join(format!("{}.srm", self.stem))
    }

    fn load_sram(&mut self) {
        let p = self.sram_path();
        match self.core.load_sram(&p) {
            Ok(true) => eprintln!("save do cartucho carregado: {}", p.display()),
            Ok(false) => {}
            Err(e) => eprintln!("falha ao ler o save do cartucho: {e}"),
        }
    }

    fn save_sram(&mut self) {
        let p = self.sram_path();
        match self.core.save_sram(&p) {
            Ok(true) => eprintln!("save do cartucho gravado: {}", p.display()),
            Ok(false) => {}
            Err(e) => eprintln!("falha ao gravar o save do cartucho: {e}"),
        }
    }

    fn status(&self, msg: &str) {
        eprintln!("{msg}");
        if let Some(w) = &self.window {
            w.set_title(&format!("Arkan · {} · {msg}", self.stem));
        }
    }

    /// Atalhos do frontend. Retorna `true` se a tecla foi consumida.
    fn hotkey(&mut self, code: KeyCode, el: &ActiveEventLoop) -> bool {
        match code {
            KeyCode::Escape => {
                self.save_sram();
                el.exit();
            }
            KeyCode::F2 => match self.core.save_state().and_then(|s| Ok(std::fs::write(self.state_path(), s)?)) {
                Ok(()) => self.status("estado salvo (slot 1)"),
                Err(e) => self.status(&format!("falha ao salvar estado: {e}")),
            },
            KeyCode::F4 => {
                let res = std::fs::read(self.state_path())
                    .map_err(arkan_libretro::Error::from)
                    .and_then(|s| self.core.load_state(&s));
                match res {
                    Ok(()) => self.status("estado carregado (slot 1)"),
                    Err(e) => self.status(&format!("falha ao carregar estado: {e}")),
                }
            }
            KeyCode::F3 => {
                self.scanlines = !self.scanlines;
                self.status(if self.scanlines { "scanlines ligadas" } else { "scanlines desligadas" });
            }
            KeyCode::F5 => {
                self.core.reset();
                self.status("reset");
            }
            KeyCode::F11 => {
                if let Some(w) = &self.window {
                    let fs = if w.fullscreen().is_some() { None } else { Some(Fullscreen::Borderless(None)) };
                    w.set_fullscreen(fs);
                }
            }
            _ => return false,
        }
        true
    }

    fn step(&mut self) {
        self.core.run_frame(self.input.state());
        self.core.drain_audio(&mut self.audio_buf);
        self.audio.push(&self.audio_buf);
        self.audio_buf.clear();
        if let Some(r) = self.renderer.as_mut() {
            self.core.with_new_frame(|f| r.upload(f));
            r.set_aspect(self.core.av().geometry.aspect());
        }
    }
}

impl ApplicationHandler for App {
    fn resumed(&mut self, el: &ActiveEventLoop) {
        if self.window.is_some() {
            return;
        }
        let g = self.core.av().geometry;
        let w = (g.base_width * self.scale) as f64;
        let h = (w / g.aspect() as f64).round();
        let attrs = Window::default_attributes()
            .with_title(format!("Arkan · {}", self.stem))
            .with_inner_size(LogicalSize::new(w, h));
        let window = match el.create_window(attrs) {
            Ok(w) => Arc::new(w),
            Err(e) => {
                eprintln!("não foi possível abrir a janela: {e}");
                el.exit();
                return;
            }
        };
        match pollster::block_on(video::Renderer::new(window.clone(), g.aspect())) {
            Ok(r) => self.renderer = Some(r),
            Err(e) => {
                eprintln!("falha na GPU: {e:#}");
                el.exit();
                return;
            }
        }
        self.window = Some(window);
        self.next_frame = Instant::now();
    }

    fn window_event(&mut self, el: &ActiveEventLoop, _id: WindowId, event: WindowEvent) {
        match event {
            WindowEvent::CloseRequested => {
                self.save_sram();
                el.exit();
            }
            WindowEvent::Resized(size) => {
                if let Some(r) = self.renderer.as_mut() {
                    r.resize(size.width, size.height);
                }
            }
            WindowEvent::KeyboardInput {
                event: KeyEvent { physical_key: PhysicalKey::Code(code), state, repeat, .. },
                ..
            } => {
                let pressed = state == ElementState::Pressed;
                if pressed && !repeat && self.hotkey(code, el) {
                    return;
                }
                self.input.key(code, pressed);
            }
            WindowEvent::RedrawRequested => {
                if let Some(r) = self.renderer.as_mut() {
                    if let Err(e) = r.render(self.scanlines) {
                        eprintln!("erro ao desenhar: {e:#}");
                    }
                }
            }
            _ => {}
        }
    }

    fn about_to_wait(&mut self, el: &ActiveEventLoop) {
        self.input.poll_gamepads();
        let now = Instant::now();
        // Se o app travou (ex.: janela arrastada), não tenta "correr atrás" dos frames perdidos.
        if now > self.next_frame + self.frame_dt * 8 {
            self.next_frame = now;
        }
        let mut ran = 0;
        while now >= self.next_frame && ran < 4 {
            self.step();
            self.next_frame += self.frame_dt;
            ran += 1;
        }
        if ran > 0 {
            if let Some(w) = &self.window {
                w.request_redraw();
            }
        }
        el.set_control_flow(ControlFlow::WaitUntil(self.next_frame));
    }
}
