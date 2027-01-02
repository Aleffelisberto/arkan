//! arkan-run: o runtime de jogo do Arkan.
//!
//! Roda um core libretro numa janela nativa, sem webview: é a peça que o hub
//! abre quando o usuário aperta "Jogar".

mod audio;
use arkan_library::battery;
mod input;
mod menu;
mod overlay;
mod rumble;
mod video;

use anyhow::{Context, Result};
use arkan_libretro::{Core, Dirs};
use arkan_library::game_settings::{next_resolution, normalize_resolution, resolution_steps};
use arkan_library::{Console, Filter2d, PostFx};
use menu::{Action, Item};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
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
  --rom <arquivo>     jogo a carregar (sem ele, o core sobe sozinho se aceitar: ex. BIOS do PS2)
  --stem <nome>       nome dos saves e ajustes do jogo [padrão: o nome do arquivo, sem extensão]
  --data <pasta>      pasta de dados (BIOS, saves, states) [padrão: arkan-data]
  --scale <n>         tamanho inicial da janela em múltiplos da resolução [padrão: video.json ou 3]
  --probe             só mostra nome, versão e extensões do core
  --headless <n>      roda n frames sem janela e testa save state (diagnóstico)
  --option <k=v>      opção do core (repetível), por cima das que o Arkan fixa
  --resume            continua de onde parou (estado gravado sozinho ao sair)
  --options           só lista as opções do core (com o jogo carregado) e sai
  --window <x,y,w,h>  posição e tamanho da janela, em pontos (o app do Arkan abre o jogo
                      por cima da própria janela)
  --rumble-test       só faz o controle vibrar (motor forte, fraco e os dois) e sai

TECLAS:
  setas  direcional     Z  B     X  A     A  Y     S  X
  Q / W  L / R          Enter  Start      Backspace  Select
  Esc  menu do Arkan (pausa)   no controle: botão central ou Start + Select
  F2  salvar estado     F4  carregar estado
  F3  scanlines         F5  reset         F11  tela cheia
";

struct Args {
    core: PathBuf,
    rom: Option<PathBuf>,
    /// Nome dos saves, quando não é o do arquivo (o hub manda no `EBOOT.PBP` do PSP).
    stem: Option<String>,
    data: PathBuf,
    scale: Option<u32>,
    probe: bool,
    headless: Option<u32>,
    list_options: bool,
    resume: bool,
    options: Vec<(String, String)>,
    window: Option<WindowGeom>,
}

/// Aberto pelo app no macOS, o jogo é um app acessório (sem Dock), e a tela cheia nativa (um
/// Space próprio) não funciona para ele: fica só maximizado. Lá usamos a tela cheia "simples",
/// que cobre o monitor inteiro (barra de menus e Dock somem) sem trocar de Space.
/// Tempo com o mouse parado até o cursor sumir, em tela cheia.
const CURSOR_IDLE: Duration = Duration::from_secs(2);

fn simple_fs(from_app: bool) -> bool {
    cfg!(target_os = "macos") && from_app
}

fn set_fullscreen(w: &Window, on: bool, from_app: bool) {
    #[cfg(target_os = "macos")]
    if simple_fs(from_app) {
        use winit::platform::macos::WindowExtMacOS;
        w.set_simple_fullscreen(on);
        above_menu_bar(w, on && w.has_focus());
        return;
    }
    let _ = from_app;
    w.set_fullscreen(on.then_some(Fullscreen::Borderless(None)));
}

/// Na tela cheia simples de um app acessório a barra de menus (do app de antes) fica por cima.
/// Com o jogo em foco a janela sobe acima dela; sem foco volta ao normal, para não cobrir os
/// outros apps.
#[cfg(target_os = "macos")]
fn above_menu_bar(w: &Window, on: bool) {
    use objc2::runtime::AnyObject;
    use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};
    let Ok(h) = w.window_handle() else { return };
    let RawWindowHandle::AppKit(h) = h.as_raw() else { return };
    // NSMainMenuWindowLevel = 24; NSNormalWindowLevel = 0
    let level: isize = if on { 25 } else { 0 };
    unsafe {
        let view = h.ns_view.as_ptr() as *mut AnyObject;
        let win: *mut AnyObject = objc2::msg_send![view, window];
        if !win.is_null() {
            let _: () = objc2::msg_send![win, setLevel: level];
            // a sombra desenha um contorno claro de 1 px em volta da tela
            let _: () = objc2::msg_send![win, setHasShadow: !on];
        }
    }
}

/// O hub em tela cheia do macOS ocupa um espaço (Space) só dele. Sem isto a janela do jogo
/// nasce no espaço da mesa e o macOS desliza até lá, como se abrisse em outra aba. Com
/// `MoveToActiveSpace` e `FullScreenAuxiliary` ela aparece no espaço onde o jogador está,
/// inclusive por cima do hub em tela cheia.
#[cfg(target_os = "macos")]
fn join_active_space(w: &Window) {
    use objc2::runtime::AnyObject;
    use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};
    let Ok(h) = w.window_handle() else { return };
    let RawWindowHandle::AppKit(h) = h.as_raw() else { return };
    // NSWindowCollectionBehaviorMoveToActiveSpace = 1 << 1, FullScreenAuxiliary = 1 << 8
    const MOVE_TO_ACTIVE_SPACE: usize = 1 << 1;
    const FULL_SCREEN_AUXILIARY: usize = 1 << 8;
    unsafe {
        let view = h.ns_view.as_ptr() as *mut AnyObject;
        let win: *mut AnyObject = objc2::msg_send![view, window];
        if !win.is_null() {
            let cur: usize = objc2::msg_send![win, collectionBehavior];
            let _: () = objc2::msg_send![win, setCollectionBehavior: cur | MOVE_TO_ACTIVE_SPACE | FULL_SCREEN_AUXILIARY];
        }
    }
}

/// Onde abrir a janela: canto de cima à esquerda e tamanho da área do jogo, em pontos.
#[derive(Clone, Copy, Debug, PartialEq)]
struct WindowGeom {
    x: f64,
    y: f64,
    w: f64,
    h: f64,
    /// a janela do app estava em tela cheia
    fs: bool,
}

impl std::str::FromStr for WindowGeom {
    type Err = anyhow::Error;
    fn from_str(s: &str) -> Result<Self> {
        let v: Vec<f64> = s.split(',').map(|p| p.trim().parse::<f64>()).collect::<Result<_, _>>()?;
        match v[..] {
            [x, y, w, h] if w >= 160.0 && h >= 120.0 => Ok(Self { x, y, w, h, fs: false }),
            [x, y, w, h, f] if w >= 160.0 && h >= 120.0 => Ok(Self { x, y, w, h, fs: f != 0.0 }),
            _ => anyhow::bail!("--window espera x,y,largura,altura[,telacheia], veio {s:?}"),
        }
    }
}

fn parse_args() -> Result<Args> {
    let mut a = pico_args::Arguments::from_env();
    if a.contains(["-h", "--help"]) {
        print!("{HELP}");
        std::process::exit(0);
    }
    if a.contains("--rumble-test") {
        rumble::test();
        std::process::exit(0);
    }
    let args = Args {
        probe: a.contains("--probe"),
        core: a.value_from_os_str("--core", |s| Ok::<_, std::convert::Infallible>(PathBuf::from(s)))?,
        rom: a.opt_value_from_os_str("--rom", |s| Ok::<_, std::convert::Infallible>(PathBuf::from(s)))?,
        stem: a.opt_value_from_str("--stem")?,
        data: a
            .opt_value_from_os_str("--data", |s| Ok::<_, std::convert::Infallible>(PathBuf::from(s)))?
            .unwrap_or_else(|| PathBuf::from("arkan-data")),
        scale: a.opt_value_from_str("--scale")?,
        headless: a.opt_value_from_str("--headless")?,
        list_options: a.contains("--options"),
        resume: a.contains("--resume"),
        window: a.opt_value_from_str("--window")?,
        options: a
            .values_from_str::<_, String>("--option")?
            .into_iter()
            .map(|o| match o.split_once('=') {
                Some((k, v)) => Ok((k.to_string(), v.to_string())),
                None => anyhow::bail!("--option espera chave=valor, veio {o:?}"),
            })
            .collect::<Result<_>>()?,
    };
    let rest = a.finish();
    if !rest.is_empty() {
        anyhow::bail!("argumentos desconhecidos: {rest:?}\n\n{HELP}");
    }
    Ok(args)
}

/// macOS: marca a thread principal como interativa. As threads que o core cria herdam a
/// prioridade, e o sistema não as joga nos núcleos de eficiência (no M1, metade da CPU).
#[cfg(target_os = "macos")]
fn interactive_priority() {
    extern "C" {
        fn pthread_set_qos_class_self_np(qos_class: u32, relative_priority: i32) -> i32;
    }
    const QOS_CLASS_USER_INTERACTIVE: u32 = 0x21;
    unsafe {
        pthread_set_qos_class_self_np(QOS_CLASS_USER_INTERACTIVE, 0);
    }
}

#[cfg(not(target_os = "macos"))]
fn interactive_priority() {}

fn main() -> Result<()> {
    interactive_priority();
    // MoltenVK (Vulkan no Mac): deixa o Metal compilar shaders em várias threads ao mesmo
    // tempo. Um efeito novo no PS2 pode pedir vários shaders num frame só, e compilados um
    // por vez viravam uma travada perceptível. Antes de qualquer thread: set_var não é
    // seguro com outras threads lendo o ambiente.
    #[cfg(target_os = "macos")]
    if std::env::var_os("MVK_CONFIG_SHOULD_MAXIMIZE_CONCURRENT_COMPILATION").is_none() {
        std::env::set_var("MVK_CONFIG_SHOULD_MAXIMIZE_CONCURRENT_COMPILATION", "1");
    }
    let args = parse_args()?;
    let dirs = Dirs { system: args.data.join("system"), saves: args.data.join("saves") };

    if args.probe {
        let info = Core::probe(&args.core, &dirs).context("não foi possível abrir o core")?;
        println!("core: {} {}", info.name, info.version);
        println!("extensões: {}", info.extensions.join(", "));
        println!("precisa do caminho do arquivo: {}", info.need_fullpath);
        return Ok(());
    }

    // Jogos dentro de .zip são extraídos uma vez para a pasta de cache: o core precisa do arquivo.
    let rom = match &args.rom {
        Some(r) => Some(arkan_library::materialize(r, &args.data.join("cache")).context("não foi possível abrir o arquivo do jogo")?),
        None => None,
    };
    let core_file = args.core.file_name().map(|s| s.to_string_lossy().to_lowercase()).unwrap_or_default();
    // PSP: um EBOOT.PBP dentro de PSP/GAME não abre no PPSSPP por esse caminho (ver psp_boot_path)
    let rom = match rom {
        Some(r) if console_of(&core_file) == Some(Console::Psp) => {
            Some(arkan_library::psp_boot_path(&r, &args.data.join("cache")).context("não foi possível preparar o jogo de PSP")?)
        }
        r => r,
    };
    let stem = match (&args.stem, &rom) {
        // só um nome de arquivo: nada de pastas no meio
        (Some(s), _) if !s.contains(['/', '\\']) && !s.trim_matches('.').is_empty() => s.clone(),
        (_, Some(r)) => r.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_else(|| "jogo".into()),
        (_, None) => "BIOS".into(),
    };
    // Ajustes só deste jogo (hub ou menu do jogo), por cima dos gerais.
    let game = arkan_library::GameSettings::load(&args.data, &stem);
    // Preferências de vídeo (as mesmas da tela de ajustes do hub).
    let mut video = arkan_library::Video::load(&args.data);
    if let Some(s) = args.scale {
        video.scale = s.clamp(1, 8);
    }
    let mut options: Vec<(String, String)> = core_options(&core_file).iter().map(|(k, v)| (k.to_string(), v.to_string())).collect();
    // Resolução interna (do jogo, ou a geral do console), no passo que o core aceita.
    let console = console_of(&core_file);
    // Ajuste de compatibilidade da lista do Arkan (compat/jogos.toml): pelo código do disco ou
    // pelo nome. O jogador pode desligá-lo neste jogo (menu do jogo ou hub).
    let serial = match console {
        Some(Console::Ps1 | Console::Ps2 | Console::Psp) => rom.as_deref().and_then(arkan_library::disc_serial),
        _ => None,
    };
    let fix = console.and_then(|c| arkan_library::compat::find(c, serial.as_deref(), &stem));
    let fix_on = fix.filter(|_| game.compat != Some(false));
    if let Some(f) = fix_on {
        eprintln!("ajuste de compatibilidade: {} ({})", f.fix, f.title);
    }
    let res = console.map_or(1, |c| fixed_resolution(c, fix_on, &game, &video));
    if console == Some(Console::Ps1) && res > 1 {
        // Acima da nativa o PS1 desenha pela GPU (Vulkan; no macOS, via MoltenVK): o software
        // só desenha em 1×. PGXP corrige a geometria (polígonos tremendo, texturas tortas), o
        // que a resolução maior deixaria mais visível; cor de 24 bits tira o dither.
        for (k, v) in [
            ("swanstation_GPU_Renderer", "Vulkan".to_string()),
            ("swanstation_GPU_ResolutionScale", res.to_string()),
            ("swanstation_GPU_PGXPEnable", "true".into()),
            ("swanstation_GPU_PGXPCulling", "true".into()),
            ("swanstation_GPU_PGXPTextureCorrection", "true".into()),
            ("swanstation_GPU_TrueColor", "true".into()),
        ] {
            options.retain(|(ok, _)| ok != k);
            options.push((k.into(), v));
        }
    }
    if console == Some(Console::N64) && res > 1 && core_file.contains("mupen64plus_next") {
        // Acima da nativa o RDP desenha pela GPU (paraLLEl-RDP, Vulkan), que exige o RSP em
        // LLE: o paraLLEl-RSP, recompilado, é o mais rápido. O Angrylion só desenha em 1×.
        for (k, v) in [
            ("mupen64plus-rdp-plugin", "parallel".to_string()),
            ("mupen64plus-rsp-plugin", "parallel".into()),
            ("mupen64plus-parallel-rdp-upscaling", format!("{res}x")),
        ] {
            options.retain(|(ok, _)| ok != k);
            options.push((k.into(), v));
        }
    }
    if console == Some(Console::Psp) && core_file.contains("ppsspp") {
        // o PSP desenha 480×272; o core aceita qualquer múltiplo e só aplica ao carregar
        options.push(("ppsspp_internal_resolution".into(), format!("{}x{}", 480 * res, 272 * res)));
    }
    if console == Some(Console::Gba) && core_file.contains("mgba") {
        options.push(("mgba_color_correction".into(), gba_color(video.gba_color).into()));
    }
    if core_file.contains("pcsx2") {
        if let Some(bios) = ps2_bios(&dirs.system) {
            options.push(("pcsx2_bios".into(), bios));
        }
        // os valores são os rótulos do próprio core
        let res = match res {
            8 => "8x",
            4 => "4x",
            2 => "2x",
            _ => "1x (Native)",
        };
        options.push(("pcsx2_upscale_multiplier".into(), res.into()));
        for (k, v) in ps2_quality(video.ps2_enhanced) {
            options.push((k.into(), v.into()));
        }
        // a abertura da BIOS só aparece sem o Fast Boot do core
        options.push(("pcsx2_fastboot".into(), (if video.ps2_bios_intro { "disabled" } else { "enabled" }).into()));
        if game.widescreen.unwrap_or(video.widescreen) {
            options.push(("pcsx2_widescreen_hint".into(), "enabled (16:9)".into()));
        }
    }
    // por cima do que o Arkan escolheu; as opções que o jogador pôs no jogo valem por cima dele
    for (k, v) in fix_on.map(|f| &f.options).into_iter().flatten() {
        options.retain(|(ok, _)| ok != k);
        options.push((k.clone(), v.clone()));
    }
    for (k, v) in &game.options {
        options.retain(|(ok, _)| ok != k);
        options.push((k.clone(), v.clone()));
    }
    for (k, v) in &args.options {
        options.retain(|(ok, _)| ok != k);
        options.push((k.clone(), v.clone()));
    }
    let options: Vec<(&str, &str)> = options.iter().map(|(k, v)| (k.as_str(), v.as_str())).collect();
    let core = Core::load_content(&args.core, rom.as_deref(), &dirs, &options).context("não foi possível carregar o jogo")?;
    let av = core.av();
    println!(
        "{} {} · {}x{} · {:.3} fps · {:.0} Hz{}",
        core.info().name,
        core.info().version,
        av.geometry.base_width,
        av.geometry.base_height,
        av.timing.fps,
        av.timing.sample_rate,
        if core.hardware_rendered() { " · Vulkan" } else { "" }
    );

    if args.list_options {
        for d in core.option_defs() {
            let cur = core.option(&d.key).unwrap_or_default();
            println!("{} = {:?}  ({})", d.key, cur, d.desc);
            let vals: Vec<String> = d.values.iter().map(|(v, l)| if l.is_empty() || l == v { v.clone() } else { format!("{v} [{l}]") }).collect();
            println!("    {}", vals.join(" | "));
            if !d.info.is_empty() {
                println!("    {}", d.info.replace('\n', " "));
            }
        }
        return Ok(());
    }

    if let Some(frames) = args.headless {
        let resume = args.resume.then(|| dirs.saves.join(format!("{stem}.auto.state")));
        return headless(core, frames, &dirs.saves.join(format!("{stem}.ppm")), resume.as_deref());
    }

    let mut app = App::new(core, stem, dirs, args.data.clone(), video, game, fix);
    app.window_geom = args.window;
    // aberto pelo app: tela cheia segue a janela do hub, não a última escolha guardada
    if let Some(g) = args.window {
        app.video.fullscreen = g.fs;
    }
    app.load_sram();
    if args.resume {
        app.resume();
    }
    if let Some(rom) = &rom {
        app.start_cheevos(rom);
    }
    let mut builder = EventLoop::builder();
    // Aberto pelo app do Arkan (por cima da janela dele): sem ícone próprio no Dock nem no
    // Cmd+Tab, para parecer a mesma janela. O app traz o jogo para a frente quando o usuário
    // volta para o Arkan.
    #[cfg(target_os = "macos")]
    if app.window_geom.is_some() {
        use winit::platform::macos::{ActivationPolicy, EventLoopBuilderExtMacOS};
        builder.with_activation_policy(ActivationPolicy::Accessory);
    }
    let event_loop = builder.build()?;
    event_loop.run_app(&mut app)?;
    if app.restart {
        // Reabre o jogo no mesmo ponto com os ajustes novos (ex.: resolução do PS2, que o
        // core só aplica ao carregar). O core é descarregado antes, gravando memory cards.
        drop(app);
        if std::env::var_os("ARKAN_HUB").is_some() {
            // aberto pelo hub: ele reabre (um processo novo, iniciado como app de verdade)
            std::process::exit(EXIT_RESTART);
        }
        restart_with_resume();
    }
    Ok(())
}

/// Código de saída que pede ao hub para reabrir o jogo continuando do ponto gravado.
const EXIT_RESTART: i32 = 75;

/// Roda o `arkan-run` de novo com os mesmos argumentos e `--resume`. No Unix, troca o
/// processo (mesmo PID: o hub continua vendo o jogo aberto).
/// Quantos frames esperar o core expor a memória antes de desistir das conquistas.
const CHEEVOS_WAIT_FRAMES: u64 = 300;

fn restart_with_resume() {
    let exe = std::env::current_exe().unwrap_or_else(|_| PathBuf::from("arkan-run"));
    let mut args: Vec<std::ffi::OsString> = std::env::args_os().skip(1).filter(|a| a != "--resume").collect();
    args.push("--resume".into());
    let mut cmd = std::process::Command::new(&exe);
    cmd.args(&args);
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        let e = cmd.exec();
        eprintln!("não foi possível reabrir o jogo: {e}");
    }
    #[cfg(not(unix))]
    if let Err(e) = cmd.spawn() {
        eprintln!("não foi possível reabrir o jogo: {e}");
    }
}

/// Opções de core que o Arkan fixa. O Arkan entrega aos cores só um contexto Vulkan
/// (não OpenGL). PS1 e N64 ficam nos renderizadores por software na resolução nativa (os
/// mais fiéis); acima dela, `main` troca para os de Vulkan. O PS2 precisa da GPU sempre.
fn core_options(core_file: &str) -> &'static [(&'static str, &'static str)] {
    if core_file.contains("swanstation") {
        &[("swanstation_GPU_Renderer", "Software")]
    } else if core_file.contains("mupen64plus_next") {
        // Angrylion: RDP por software (preciso, multithread); exige o RSP em LLE (cxd4)
        &[("mupen64plus-rdp-plugin", "angrylion"), ("mupen64plus-rsp-plugin", "cxd4")]
    } else if core_file.contains("parallel_n64") {
        &[("parallel-n64-gfxplugin", "angrylion"), ("parallel-n64-rspplugin", "cxd4")]
    } else if core_file.contains("pcsx2") {
        // ParaLLEl PS2: renderizador Vulkan do PCSX2 (no macOS, via MoltenVK)
        &[("pcsx2_renderer", "Vulkan")]
    } else if core_file.contains("ppsspp") {
        // PPSSPP: Vulkan (o "automático" também acaba nele, mas sem depender disso) e todos
        // os quadros desenhados: pular quadros deixa o jogo travado quando o Mac aperta
        &[("ppsspp_backend", "vulkan"), ("ppsspp_frameskip", "0"), ("ppsspp_auto_frameskip", "disabled")]
    } else {
        &[]
    }
}

/// BIOS do PS2 em `system/pcsx2/bios` (onde o ParaLLEl PS2 procura). O core não escolhe
/// sozinho: sem a opção `pcsx2_bios`, ele recusa o jogo mesmo com a BIOS na pasta.
fn ps2_bios(system: &Path) -> Option<String> {
    let mut names: Vec<String> = std::fs::read_dir(system.join("pcsx2/bios"))
        .ok()?
        .flatten()
        .filter(|e| e.metadata().is_ok_and(|m| m.is_file() && m.len() == 4 * 1024 * 1024))
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .filter(|n| n.to_lowercase().ends_with(".bin"))
        .collect();
    names.sort();
    names.into_iter().next()
}

/// Frames mínimos antes de um save state. O ParaLLEl PS2 trava (para sempre, dentro do
/// core) se o estado é salvo no primeiro segundo do boot; 5 s dão folga.
fn min_frames_before_state(core: &Core) -> u64 {
    if core.info().name.to_lowercase().contains("ps2") {
        300
    } else {
        0
    }
}

/// Roda sem janela: útil para testar um core/jogo e o ciclo de save state em CI.
fn headless(mut core: Core, frames: u32, ppm: &Path, resume: Option<&Path>) -> Result<()> {
    let mut audio = Vec::new();
    // último frame visto (jogos e demos com tela parada só mandam frames repetidos)
    let mut last = arkan_libretro::Frame::default();
    let mut n_frame = 0u64;
    let mut run = |core: &mut Core, audio: &mut Vec<i16>| {
        n_frame += 1;
        let t0 = Instant::now();
        core.run_frame([0; arkan_libretro::PORTS]);
        let d = t0.elapsed();
        let gpu = arkan_libretro::vulkan::take_gpu_wait();
        if d > Duration::from_millis(50) {
            eprintln!("engasgo: frame {n_frame} levou {:.0} ms (esperando a GPU {:.0} ms)", d.as_secs_f64() * 1000.0, gpu.as_secs_f64() * 1000.0);
        }
        core.drain_audio(audio);
        core.with_new_frame(|f| last.clone_from(f));
    };
    // --resume: mede a partir do estado gravado ao sair (ex.: no meio da jogatina)
    if let Some(p) = resume {
        for _ in 0..min_frames_before_state(&core) {
            run(&mut core, &mut audio);
        }
        core.load_state(&std::fs::read(p).with_context(|| format!("sem estado em {}", p.display()))?)?;
        eprintln!("  continuando de {}", p.display());
    }
    let start = Instant::now();
    let (mut lap, mut lap_n) = (start, 0);
    for n in 1..=frames {
        run(&mut core, &mut audio);
        if n % 300 == 0 || (n < 300 && n % 60 == 0) {
            // fps dos últimos frames (o começo inclui compilar shaders e aquecer o JIT)
            eprintln!("  {n} frames · {:.1} fps", (n - lap_n) as f64 / lap.elapsed().as_secs_f64());
            (lap, lap_n) = (Instant::now(), n);
        }
    }
    eprintln!("  {frames} frames em {:.1} s; testando save state", start.elapsed().as_secs_f64());
    for _ in frames as u64..min_frames_before_state(&core) {
        run(&mut core, &mut audio);
    }
    let state = core.save_state()?;
    for _ in 0..30 {
        run(&mut core, &mut audio);
    }
    core.load_state(&state)?;
    run(&mut core, &mut audio);
    let saved = last.width > 0 && {
        let mut out = format!("P6\n{} {}\n255\n", last.width, last.height).into_bytes();
        out.extend(last.rgba.chunks_exact(4).flat_map(|p| [p[0], p[1], p[2]]));
        std::fs::write(ppm, out).is_ok()
    };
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
    data: PathBuf,
    video: arkan_library::Video,
    window: Option<Arc<Window>>,
    renderer: Option<video::Renderer>,
    audio: audio::Audio,
    input: input::Input,
    audio_buf: Vec<i16>,
    frame_dt: Duration,
    next_frame: Instant,
    scanlines: bool,
    /// Diagnóstico: ARKAN_AUTOQUIT=<segundos> fecha o jogo sozinho.
    quit_at: Option<Instant>,
    /// Diagnóstico: ARKAN_MENU=<segundos> abre o menu sozinho (para capturas de tela);
    /// com ARKAN_MENU_CHEEVOS=1, já na lista de conquistas.
    menu_at: Option<Instant>,
    had_focus: bool,
    /// Nome do jogo para o menu ("The Legend of Zelda: A Link to the Past").
    title: String,
    menu: menu::Menu,
    fonts: overlay::Fonts,
    toast: Option<(String, Instant)>,
    /// Avisos esperando a vez (conquistas chegam enquanto outro aviso está na tela).
    toasts: std::collections::VecDeque<(String, Duration)>,
    /// bateria do computador (None em desktop), lida por uma thread a cada minuto
    battery: std::sync::Arc<std::sync::Mutex<Option<battery::Battery>>>,
    battery_seen: Option<battery::Battery>,
    /// menor faixa já avisada nesta descarga (20, depois 10); volta a 100 na tomada
    battery_warned: u8,
    /// Carga dos controles, para o menu, e o último aviso de controle fraco (como `battery_warned`).
    pads: Vec<battery::Pad>,
    pad_warned: u8,
    next_battery: Instant,
    /// RetroAchievements (modo casual), se o usuário entrou na conta pelo hub.
    cheevos: Option<arkan_cheevos::Session>,
    /// Jogo à espera da memória do core para ligar as conquistas (o Mupen64Plus-Next
    /// só aloca a RAM do N64 no primeiro frame).
    cheevos_rom: Option<PathBuf>,
    /// Último retrato das conquistas (para o item do menu).
    cheevo_progress: Option<arkan_cheevos::GameProgress>,
    /// Lista de conquistas aberta no menu.
    cheevo_view: Option<menu::CheevoView>,
    /// quando mostrar a dica do começo (espera os controles aparecerem para saber qual dar)
    start_hint: Option<Instant>,
    /// lista de atalhos por cima do menu (botão central segurado ou item "Atalhos")
    shortcuts: bool,
    /// controle caiu no meio do jogo: Some(false) esperando, Some(true) já voltou
    pad_lost: Option<bool>,
    /// `--window`: posição e tamanho pedidos pelo app.
    window_geom: Option<WindowGeom>,
    /// A camada de interface precisa ser redesenhada.
    dirty: bool,
    /// Frames rodados desde que o jogo abriu.
    frames: u64,
    /// SRAM como estava na última gravação (para gravar de novo só quando muda).
    sram_saved: Option<Vec<u8>>,
    next_sram_check: Instant,
    /// `ARKAN_FPS=1`: mede e imprime a cada 5 s quanto tempo vai em emular e desenhar
    stats: Option<Stats>,
    /// jogo de PS2: o menu ganha resolução e widescreen
    /// console do core, quando o Arkan o conhece (resolução, widescreen do PS2)
    console: Option<Console>,
    /// console 3D (PS1, N64, PS2): pode usar o redimensionamento nítido
    is_3d: bool,
    /// ajustes só deste jogo (`games/<jogo>.json`)
    game: arkan_library::GameSettings,
    /// ajuste de compatibilidade da lista do Arkan para este jogo (ligado ou não: `game.compat`)
    fix: Option<&'static arkan_library::compat::Fix>,
    /// sair e reabrir no mesmo ponto (ajuste que o core só lê ao carregar)
    restart: bool,
    /// Saves de saída já gravados (o `quit` e o `exiting` podem rodar os dois).
    exit_saved: bool,
    /// O ponto de "continuar" já foi gravado nesta sessão (o da sessão anterior virou `.prev`).
    auto_rotated: bool,
    /// Próximo frame em que o ponto de "continuar" é gravado sozinho.
    next_autosave: u64,
    /// Gravação em disco do ponto de "continuar" rodando em segundo plano.
    autosave_job: Option<std::thread::JoinHandle<()>>,
    rumble: rumble::Rumble,
    /// Próxima vez de pedir ao macOS os botões Home e Captura do controle.
    next_claim: Instant,
    /// Cmd segurado (para o Cmd+Q).
    cmd_held: bool,
    /// Em tela cheia o cursor some depois de um tempo parado e volta ao mexer o mouse.
    cursor_hidden: bool,
    /// O menu foi usado pelo controle por último: as dicas do rodapé mostram A/B, não Enter/Esc.
    pad_nav: bool,
    cursor_moved: Instant,
    /// Carregar o estado de "continuar" assim que o jogo puder.
    pending_resume: bool,
    /// Volume do computador para o menu: lido numa thread ao abrir o menu (o `osascript`
    /// leva ~0,2 s). `None` enquanto lê; `Some(None)` se o sistema não deixa mudar.
    sys_vol: Option<Option<u8>>,
    sys_vol_rx: Option<std::sync::mpsc::Receiver<Option<u8>>>,
}

const TOAST: Duration = Duration::from_millis(2500);
/// De quanto em quanto tempo a SRAM é conferida e gravada se mudou (crash não perde o save).
const SRAM_EVERY: Duration = Duration::from_secs(30);
/// De quanto em quanto tempo de jogo o ponto de "continuar" é gravado sozinho
/// (`ARKAN_AUTOSAVE_SECS` muda, para testes).
fn autosave_every() -> Duration {
    let secs = std::env::var("ARKAN_AUTOSAVE_SECS").ok().and_then(|s| s.parse().ok()).unwrap_or(300);
    Duration::from_secs(secs)
}

/// Quantos jogadores o console do core aceita: 4 no N64, 1 nos portáteis (GBA e PSP jogavam
/// em rede entre aparelhos) e 2 no resto, como nas entradas dos aparelhos.
fn players_for(core_name: &str) -> usize {
    let n = core_name.to_lowercase();
    if n.contains("n64") || n.contains("mupen") {
        4
    } else if n.contains("gba") || n.contains("ppsspp") {
        1
    } else {
        2
    }
}

impl App {
    fn new(
        mut core: Core,
        stem: String,
        dirs: Dirs,
        data: PathBuf,
        video: arkan_library::Video,
        game: arkan_library::GameSettings,
        fix: Option<&'static arkan_library::compat::Fix>,
    ) -> Self {
        // N64: as setas e o analógico esquerdo controlam o analógico do console.
        // PS2 e PSP: analógico e direcional separados, como nos aparelhos.
        let name = core.info().name.to_lowercase();
        let mode = if name.contains("n64") || name.contains("mupen") {
            input::Mode::Analog
        } else if name.contains("ps2") || name.contains("pcsx2") || name.contains("ppsspp") {
            input::Mode::DualAnalog
        } else {
            input::Mode::Digital
        };
        let players = players_for(&name);
        core.connect_ports(players);
        let av = core.av();
        Self {
            audio: {
                let mut a = audio::Audio::new(av.timing.sample_rate);
                a.set_volume(video.game_volume);
                a
            },
            input: input::Input::new(mode, players, &arkan_library::controls::Controls::load(&data), arkan_library::controls::gamesir_addresses(&data)),
            frame_dt: Duration::from_secs_f64(1.0 / av.timing.fps.max(1.0)),
            next_frame: Instant::now(),
            audio_buf: Vec::with_capacity(4096),
            window: None,
            renderer: None,
            scanlines: video.scanlines,
            quit_at: std::env::var("ARKAN_AUTOQUIT")
                .ok()
                .and_then(|s| s.parse::<f64>().ok())
                .map(|s| Instant::now() + Duration::from_secs_f64(s)),
            core,
            title: arkan_library::display_title(&stem).0,
            stem,
            dirs,
            data,
            video,
            menu: menu::Menu::new(),
            had_focus: false,
            menu_at: std::env::var("ARKAN_MENU")
                .ok()
                .and_then(|s| s.parse::<f64>().ok())
                .map(|s| Instant::now() + Duration::from_secs_f64(s)),
            fonts: overlay::Fonts::new(),
            toast: None,
            start_hint: Some(Instant::now() + Duration::from_millis(800)),
            dirty: true,
            frames: 0,
            sram_saved: None,
            next_sram_check: Instant::now() + SRAM_EVERY,
            stats: std::env::var_os("ARKAN_FPS").map(|_| Stats::new()),
            console: console_of(&name),
            is_3d: ["ps2", "pcsx2", "swanstation", "duckstation", "beetle psx", "mednafen psx", "n64", "mupen", "ppsspp"].iter().any(|k| name.contains(k)),
            game,
            fix,
            restart: false,
            exit_saved: false,
            auto_rotated: false,
            next_autosave: 0,
            autosave_job: None,
            rumble: rumble::Rumble::new(),
            next_claim: Instant::now(),
            cmd_held: false,
            cursor_hidden: false,
            pad_nav: false,
            cursor_moved: Instant::now(),
            pending_resume: false,
            sys_vol: None,
            sys_vol_rx: None,
            toasts: Default::default(),
            battery: battery::watch(),
            battery_seen: None,
            battery_warned: 100,
            pads: Vec::new(),
            pad_warned: 100,
            next_battery: Instant::now(),
            cheevos: None,
            cheevos_rom: None,
            cheevo_progress: None,
            cheevo_view: None,
            shortcuts: false,
            pad_lost: None,
            window_geom: None,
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
        self.sram_saved = self.core.sram_snapshot();
    }

    /// Grava a SRAM se ela mudou desde a última vez.
    fn flush_sram(&mut self) {
        let now = self.core.sram_snapshot();
        if now.is_some() && now != self.sram_saved {
            self.save_sram();
        }
    }

    /// Estado de "continuar de onde parou": gravado sozinho ao sair.
    fn auto_state_path(&self) -> PathBuf {
        self.dirs.saves.join(format!("{}.auto.state", self.stem))
    }

    /// Ponto de "continuar" da sessão anterior (o hub oferece voltar a ele).
    fn prev_state_path(&self) -> PathBuf {
        self.dirs.saves.join(format!("{}.auto.prev.state", self.stem))
    }

    /// Pode gravar o ponto de "continuar"? Não logo no começo (sobrescreveria o ponto
    /// bom com a tela de abertura) nem antes de carregar o ponto pedido.
    fn can_save_auto_state(&self) -> bool {
        self.frames >= min_frames_before_state(&self.core).max(60) && !self.pending_resume
    }

    /// Na primeira gravação da sessão, o ponto que existia vira `.prev`.
    fn rotate_auto_state(&mut self) {
        if std::mem::replace(&mut self.auto_rotated, true) {
            return;
        }
        let (cur, prev) = (self.auto_state_path(), self.prev_state_path());
        if cur.exists() {
            if let Err(e) = std::fs::rename(&cur, &prev) {
                eprintln!("falha ao guardar o ponto anterior: {e}");
            }
        }
    }

    /// Espera a gravação em segundo plano terminar (antes de gravar de novo ou de sair).
    fn wait_autosave(&mut self) {
        if let Some(job) = self.autosave_job.take() {
            let _ = job.join();
        }
    }

    /// Ao sair: grava na hora, esperando o disco.
    fn save_auto_state(&mut self) {
        self.wait_autosave();
        if !self.can_save_auto_state() {
            return; // jogo mal começou: não vale sobrescrever o ponto anterior
        }
        let data = match self.core.save_state() {
            Ok(d) => d,
            Err(e) => return eprintln!("falha ao gravar o progresso: {e}"),
        };
        self.rotate_auto_state();
        match arkan_library::write_atomic(&self.auto_state_path(), &data) {
            Ok(()) => eprintln!("progresso gravado para continuar depois: {}", self.auto_state_path().display()),
            Err(e) => eprintln!("falha ao gravar o progresso: {e}"),
        }
    }

    /// Durante o jogo: tira o retrato do estado (rápido) e grava no disco em segundo
    /// plano, para uma queda ou travada não levar a jogatina toda.
    fn autosave(&mut self) {
        if self.autosave_job.as_ref().is_some_and(|j| !j.is_finished()) || !self.can_save_auto_state() {
            return;
        }
        self.wait_autosave();
        let t0 = Instant::now();
        let data = match self.core.save_state() {
            Ok(d) => d,
            Err(e) => return eprintln!("falha ao gravar o progresso: {e}"),
        };
        let took = t0.elapsed();
        self.rotate_auto_state();
        let path = self.auto_state_path();
        let job = std::thread::Builder::new().name("autosave".into()).spawn(move || match arkan_library::write_atomic(&path, &data) {
            Ok(()) => eprintln!("progresso gravado sozinho ({} MB, retrato em {} ms)", data.len() / 1_000_000, took.as_millis()),
            Err(e) => eprintln!("falha ao gravar o progresso: {e}"),
        });
        match job {
            Ok(j) => self.autosave_job = Some(j),
            Err(e) => eprintln!("falha ao gravar o progresso: {e}"),
        }
    }

    /// Carrega o estado gravado ao sair da última vez (`--resume`).
    fn resume(&mut self) {
        self.pending_resume = self.auto_state_path().exists();
    }

    /// Saves de saída: SRAM e o ponto de "continuar". Roda uma vez só.
    fn save_on_exit(&mut self) {
        if std::mem::replace(&mut self.exit_saved, true) {
            return;
        }
        self.set_rumble((0, 0));
        self.rumble.stop();
        self.save_sram();
        self.save_auto_state();
    }

    /// Vibração nos controles: pelo HID (GameSir no macOS) e pelo force feedback do gilrs.
    fn set_rumble(&mut self, s: rumble::Strength) {
        let s = if self.video.rumble { s } else { (0, 0) };
        self.rumble.set(s);
        self.input.rumble(s);
    }

    fn save_sram(&mut self) {
        self.sram_saved = self.core.sram_snapshot();
        let p = self.sram_path();
        match self.core.save_sram(&p) {
            Ok(true) => eprintln!("save do cartucho gravado: {}", p.display()),
            Ok(false) => {}
            Err(e) => eprintln!("falha ao gravar o save do cartucho: {e}"),
        }
    }

    fn start_cheevos(&mut self, rom: &Path) {
        self.cheevos_rom = None;
        let Some(account) = arkan_cheevos::Account::load(&self.data) else { return };
        let info = self.core.info();
        let Some(console) = arkan_cheevos::Console::detect(rom, &info.name) else { return };
        // sem a RAM principal ainda: tenta de novo nos próximos frames
        if self.core.memory_region(arkan_cheevos::MEMORY_SYSTEM_RAM).is_none()
            && self.core.memory_maps().is_empty()
            && self.frames < CHEEVOS_WAIT_FRAMES
        {
            self.cheevos_rom = Some(rom.to_path_buf());
            return;
        }
        // a rcheevos monta o espaço de endereços do console a partir disto
        let ids = [arkan_cheevos::MEMORY_SAVE_RAM, arkan_cheevos::MEMORY_SYSTEM_RAM, arkan_cheevos::MEMORY_VIDEO_RAM];
        let memory = arkan_cheevos::Memory {
            regions: ids
                .into_iter()
                .filter_map(|id| self.core.memory_region(id).map(|(ptr, len)| (id, arkan_cheevos::Region { ptr, len })))
                .collect(),
            maps: self
                .core
                .memory_maps()
                .into_iter()
                .map(|d| arkan_cheevos::MemoryDescriptor {
                    flags: d.flags,
                    ptr: d.ptr,
                    offset: d.offset,
                    start: d.start,
                    select: d.select,
                    disconnect: d.disconnect,
                    len: d.len,
                    addrspace: d.addrspace,
                })
                .collect(),
        };
        match arkan_cheevos::Session::start(&account, &self.data, rom, console, (&info.name, &info.version), &memory) {
            Ok(s) => self.cheevos = Some(s),
            Err(msg) => {
                eprintln!("{msg}");
                self.queue_toast(msg, Duration::from_secs(5));
            }
        }
    }

    /// Atualiza a bateria do menu e avisa uma vez ao passar de 20% e de 10% fora da tomada.
    fn check_battery(&mut self) {
        self.check_pads();
        let b = self.battery.lock().ok().and_then(|g| *g);
        if b != self.battery_seen {
            self.battery_seen = b;
            self.dirty |= self.menu.open;
        }
        let Some(b) = b else { return };
        if b.plugged {
            self.battery_warned = 100;
            return;
        }
        let band = if b.pct <= 10 { 10 } else if b.pct <= battery::LOW { battery::LOW } else { return };
        if band < self.battery_warned {
            self.battery_warned = band;
            let msg = if band == 10 {
                format!("Bateria em {}% · ligue o carregador para não perder o jogo", b.pct)
            } else {
                format!("Bateria em {}% · bom ligar o carregador", b.pct)
            };
            self.queue_toast(msg, Duration::from_secs(6));
        }
    }

    /// O mesmo para os controles: avisa ao passar de 20% e de 10% fora do cabo.
    fn check_pads(&mut self) {
        let pads = self.input.pad_power();
        if pads != self.pads {
            self.pads = pads;
            self.dirty |= self.menu.open;
        }
        let Some(pct) = self.pads.iter().filter(|p| !p.plugged).filter_map(|p| p.pct).min() else {
            self.pad_warned = 100;
            return;
        };
        let band = if pct <= 10 { 10 } else if pct <= battery::LOW { battery::LOW } else { 100 };
        if band == 100 {
            self.pad_warned = 100;
        } else if band < self.pad_warned {
            self.pad_warned = band;
            self.queue_toast(format!("Controle com {pct}% de bateria · bom pôr para carregar"), Duration::from_secs(6));
        }
    }

    /// Põe um aviso na fila (não interrompe o que está na tela).
    fn queue_toast(&mut self, msg: String, dur: Duration) {
        self.toasts.push_back((msg, dur));
    }

    fn cheevo_events(&mut self) {
        let Some(c) = self.cheevos.as_mut() else { return };
        if self.menu.open {
            c.idle();
        }
        use arkan_cheevos::Event;
        let events = c.pump();
        // retrato para a tela de conquistas do hub: ao carregar e a cada conquista
        if events.iter().any(|e| matches!(e, Event::GameLoaded { .. } | Event::Unlocked { .. } | Event::Completed { .. })) {
            if let Some(p) = c.progress() {
                if let Err(e) = p.save(&self.data, &self.stem) {
                    eprintln!("falha ao gravar o progresso das conquistas: {e}");
                }
                self.cheevo_progress = Some(p);
            }
        }
        for e in events {
            eprintln!("RetroAchievements: {e:?}");
            match e {
                Event::GameLoaded { unlocked, total, .. } => {
                    self.queue_toast(format!("RetroAchievements · {unlocked} de {total} conquistas"), Duration::from_secs(4))
                }
                Event::NoAchievements => {
                    self.queue_toast("Este jogo não tem conquistas no RetroAchievements".into(), Duration::from_secs(3))
                }
                Event::Unlocked { title, points, .. } => {
                    self.queue_toast(format!("Conquista desbloqueada: {title} · {points} pts"), Duration::from_secs(5))
                }
                Event::Completed { title } => {
                    self.queue_toast(format!("Todas as conquistas de {title}!"), Duration::from_secs(6))
                }
                Event::Error(msg) => self.queue_toast(msg, Duration::from_secs(5)),
                Event::Notice(msg) => self.queue_toast(msg, Duration::from_secs(5)),
            }
        }
    }

    fn status(&mut self, msg: &str) {
        eprintln!("{msg}");
        self.toast = Some((msg.to_string(), Instant::now() + TOAST));
        self.dirty = true;
    }

    /// Como esticar o frame: bicúbico nítido nos consoles 3D (se ligado), o filtro escolhido
    /// no SNES e no GBA, pixel cru no resto.
    fn filter(&self) -> video::Filter {
        if self.is_3d {
            return if self.video.sharp_3d { video::Filter::Sharp } else { video::Filter::Pixel };
        }
        match self.console.and_then(|c| self.video.filter(c)) {
            Some(Filter2d::Smooth) => video::Filter::Smooth,
            Some(Filter2d::Crt) => video::Filter::Crt,
            Some(Filter2d::Lcd) => video::Filter::Lcd,
            Some(Filter2d::Pixel) | None => video::Filter::Pixel,
        }
    }

    /// Pós-processamento: só nos consoles 3D.
    fn post(&self) -> Option<video::Post> {
        if !self.is_3d {
            return None;
        }
        match self.video.postfx {
            PostFx::Off => None,
            PostFx::Aa => Some(video::Post { fxaa: true, vibrance: 0.0 }),
            PostFx::AaColor => Some(video::Post { fxaa: true, vibrance: 0.25 }),
        }
    }

    /// Grava scanlines e tela cheia para a próxima vez (e para a tela de ajustes do hub).
    fn save_video(&mut self) {
        self.video.scanlines = self.scanlines;
        if let Err(e) = self.video.save(&self.data) {
            eprintln!("falha ao gravar preferências de vídeo: {e}");
        }
    }

    fn items(&self) -> Vec<Item> {
        let state = std::fs::metadata(self.state_path()).and_then(|m| m.modified()).ok();
        let mut items = vec![
            Item { action: Action::Resume, label: "Continuar", value: String::new(), enabled: true, note: None },
            Item { action: Action::Save, label: "Salvar estado", value: "slot 1".into(), enabled: true, note: None },
            Item {
                action: Action::Load,
                label: "Carregar estado",
                value: state.map(|t| ago(t.elapsed().unwrap_or_default())).unwrap_or_else(|| "vazio".into()),
                enabled: state.is_some(),
                note: None,
            },
            Item { action: Action::Reset, label: "Reiniciar o jogo", value: String::new(), enabled: true, note: None },
        ];
        // conquistas: só com a sessão do RetroAchievements ativa
        if self.cheevos.is_some() {
            let value = match &self.cheevo_progress {
                Some(p) => format!("{} de {}", p.unlocked(), p.achievements.len()),
                None => "carregando".into(),
            };
            items.push(Item { action: Action::Cheevos, label: "Conquistas", value, enabled: self.cheevo_progress.is_some(), note: None });
        }
        items.extend([
            Item { action: Action::Scanlines, label: "Scanlines", value: (if self.scanlines { "ligadas" } else { "desligadas" }).into(), enabled: true, note: None },
            Item { action: Action::Fullscreen, label: "Tela cheia", value: (if self.video.fullscreen { "ligada" } else { "desligada" }).into(), enabled: true, note: None },
            Item {
                action: Action::Volume,
                label: "Volume do jogo",
                value: volume_label(self.video.game_volume),
                enabled: true,
                // só o do jogo: o do computador (e a música de outro programa) fica como está
                note: None,
            },
        ]);
        // o volume do computador, para mexer na música sem levantar; some onde não dá
        if self.sys_vol != Some(None) {
            items.push(Item {
                action: Action::SysVolume,
                label: "Volume do computador",
                value: match self.sys_vol {
                    Some(Some(v)) => volume_label(v),
                    _ => "…".into(),
                },
                enabled: true,
                note: None,
            });
        }
        if self.is_3d {
            items.push(Item {
                action: Action::Sharp,
                label: "Imagem",
                value: (if self.video.sharp_3d { "nítida (bicúbico)" } else { "pixel cru" }).into(),
                enabled: true,
                note: None,
            });
        }
        if self.is_3d {
            items.push(Item { action: Action::PostFx, label: "Realce", value: self.video.postfx.label().into(), enabled: true, note: None });
        }
        if self.console == Some(Console::Ps2) {
            let v = if self.video.ps2_enhanced { "nítidas (16×)" } else { "originais" };
            items.push(Item { action: Action::Ps2Quality, label: "Texturas", value: v.into(), enabled: true, note: None });
            let v = if self.video.ps2_bios_intro { "mostrar" } else { "pular" };
            items.push(Item { action: Action::Ps2Intro, label: "Abertura do PS2", value: v.into(), enabled: true, note: None });
        }
        if let Some(f) = self.console.and_then(|c| self.video.filter(c)) {
            items.push(Item { action: Action::Filter, label: "Filtro", value: f.label().into(), enabled: true, note: None });
        }
        if self.console == Some(Console::Gba) {
            let v = if self.video.gba_color { "como no aparelho" } else { "cruas" };
            items.push(Item { action: Action::GbaColor, label: "Cores", value: v.into(), enabled: true, note: None });
        }
        if matches!(self.console, Some(Console::Ps1 | Console::Ps2 | Console::N64)) {
            let v = if self.video.rumble { "ligada" } else { "desligada" };
            items.push(Item { action: Action::Rumble, label: "Vibração", value: v.into(), enabled: true, note: None });
        }
        // trocar reabre o jogo no mesmo ponto: só depois que dá para gravar o estado
        let ready = self.frames > min_frames_before_state(&self.core).max(60) && !self.pending_resume;
        if let Some(c) = self.console.filter(|c| !resolution_steps(*c).is_empty()) {
            let res = self.resolution(c);
            // travada pelo ajuste de compatibilidade: mostra o valor real e não muda
            let locked = self.fix_on().is_some_and(|f| f.resolution.is_some());
            items.push(Item {
                action: Action::Resolution,
                label: "Resolução",
                value: if locked { format!("{} (fixa neste jogo)", resolution_label(c, res)) } else { resolution_label(c, res).into() },
                enabled: ready && !locked,
                note: None,
            });
        }
        if self.console == Some(Console::Ps2) {
            let ws = self.game.widescreen.unwrap_or(self.video.widescreen);
            items.push(Item {
                action: Action::Widescreen,
                label: "Widescreen 16:9",
                value: (if ws { "ligado" } else { "desligado" }).into(),
                enabled: ready,
                note: None,
            });
        }
        if let Some(f) = self.fix {
            let on = self.game.compat != Some(false);
            let mut note = f.reason.clone();
            if let Some(url) = &f.issue {
                note.push_str(&format!(" Bug: {}", url.trim_start_matches("https://")));
            }
            let ok = if self.pad_nav { "A" } else { "Enter" };
            note.push_str(&if on { format!(" {ok} desliga (reabre o jogo).") } else { format!(" {ok} liga de novo (reabre o jogo).") });
            items.push(Item {
                action: Action::Compat,
                label: "Ajuste automático",
                value: if on { f.fix.clone() } else { "desligado".into() },
                enabled: ready,
                note: Some(note),
            });
        }
        // mais de um controle num jogo para vários: quem é quem, e trocar
        let lineup = self.input.lineup();
        if self.input.players() > 1 && lineup.len() > 1 {
            let note = lineup.iter().map(|(p, n)| format!("Jogador {}: {n}", p + 1)).collect::<Vec<_>>().join(" · ");
            items.push(Item { action: Action::Players, label: "Trocar jogadores", value: String::new(), enabled: true, note: Some(note) });
        }
        items.push(Item { action: Action::Shortcuts, label: "Atalhos", value: String::new(), enabled: true, note: None });
        items.push(Item { action: Action::Quit, label: "Sair para o Arkan", value: String::new(), enabled: true, note: None });
        items
    }

    /// Resolução interna em uso: a fixa do ajuste de compatibilidade, a do jogo, ou a geral do console.
    fn resolution(&self, c: Console) -> u32 {
        fixed_resolution(c, self.fix_on(), &self.game, &self.video)
    }

    /// Ajuste de compatibilidade, se o jogador não o desligou neste jogo.
    fn fix_on(&self) -> Option<&'static arkan_library::compat::Fix> {
        self.fix.filter(|_| self.game.compat != Some(false))
    }

    /// Grava os ajustes deste jogo e reabre no mesmo ponto.
    fn apply_game_settings(&mut self, msg: &str, el: &ActiveEventLoop) {
        if let Err(e) = self.game.save(&self.data, &self.stem) {
            self.status(&format!("Não deu para gravar o ajuste: {e}"));
            return;
        }
        eprintln!("{msg}: reabrindo o jogo no mesmo ponto");
        self.restart = true;
        self.quit(el);
    }

    fn set_cursor_hidden(&mut self, hide: bool) {
        if hide != self.cursor_hidden {
            if let Some(w) = &self.window {
                w.set_cursor_visible(!hide);
                self.cursor_hidden = hide;
            }
        }
    }

    fn open_menu(&mut self) {
        if self.menu.open {
            return;
        }
        self.menu.open = true;
        self.menu.sel = 0;
        // o volume pode ter mudado fora do Arkan desde a última vez
        if self.sys_vol != Some(None) {
            let (tx, rx) = std::sync::mpsc::channel();
            std::thread::spawn(move || {
                let _ = tx.send(arkan_library::sysvol::get());
            });
            self.sys_vol_rx = Some(rx);
        }
        // pausado não vibra
        self.set_rumble((0, 0));
        self.input.clear();
        self.toast = None;
        self.dirty = true;
    }

    fn close_menu(&mut self) {
        self.menu.open = false;
        self.cheevo_view = None;
        self.shortcuts = false;
        self.pad_lost = None;
        self.input.clear();
        self.next_frame = Instant::now();
        self.dirty = true;
    }

    fn quit(&mut self, el: &ActiveEventLoop) {
        self.save_on_exit();
        el.exit();
    }

    fn act(&mut self, a: Action, el: &ActiveEventLoop) {
        match a {
            Action::Resume => self.close_menu(),
            Action::Players => {
                self.input.rotate_players();
                self.dirty = true;
            }
            Action::Shortcuts => {
                self.shortcuts = true;
                self.dirty = true;
            }
            Action::Cheevos => {
                // direto da sessão: inclui o progresso medido agora (ex.: "3/10")
                let p = self.cheevos.as_ref().and_then(|c| c.progress()).or_else(|| self.cheevo_progress.clone());
                if let Some(p) = p {
                    self.cheevo_view = Some(menu::CheevoView::new(p));
                    self.dirty = true;
                }
            }
            Action::Save => {
                self.close_menu();
                self.save_state();
            }
            Action::Load => {
                self.close_menu();
                self.load_state();
            }
            Action::Reset => {
                self.close_menu();
                self.core.reset();
                self.status("Jogo reiniciado");
            }
            Action::Scanlines => {
                self.scanlines = !self.scanlines;
                self.save_video();
                self.dirty = true;
            }
            Action::Sharp => {
                self.video.sharp_3d = !self.video.sharp_3d;
                self.save_video();
                self.dirty = true;
                if let Some(w) = &self.window {
                    w.request_redraw();
                }
            }
            Action::Filter => {
                if let Some(c) = self.console {
                    let choices = Filter2d::choices(c);
                    let cur = self.video.filter(c).unwrap_or_default();
                    let i = choices.iter().position(|f| *f == cur).map_or(0, |i| (i + 1) % choices.len());
                    if let Some(f) = choices.get(i) {
                        self.video.set_filter(c, *f);
                        self.save_video();
                    }
                }
                self.dirty = true;
                if let Some(w) = &self.window {
                    w.request_redraw();
                }
            }
            Action::PostFx => {
                self.video.postfx = self.video.postfx.next();
                self.save_video();
                self.dirty = true;
                if let Some(w) = &self.window {
                    w.request_redraw();
                }
            }
            Action::Ps2Quality => {
                self.video.ps2_enhanced = !self.video.ps2_enhanced;
                for (k, v) in ps2_quality(self.video.ps2_enhanced) {
                    self.core.set_option(k, v);
                }
                self.save_video();
                self.dirty = true;
            }
            // A (ou Enter) sobe de 10 em 10 e dá a volta; ◀ ▶ sobem e descem (menu_nav)
            Action::Volume => {
                let v = self.video.game_volume;
                self.set_volume(if v >= 100 { 0 } else { v / 10 * 10 + 10 });
            }
            Action::SysVolume => {
                if let Some(Some(v)) = self.sys_vol {
                    self.set_sys_volume(if v >= 100 { 0 } else { arkan_library::sysvol::step(v, true) });
                }
            }
            Action::Rumble => {
                self.video.rumble = !self.video.rumble;
                self.save_video();
                self.status(if self.video.rumble { "Vibração ligada" } else { "Vibração desligada" });
                self.dirty = true;
            }
            Action::Ps2Intro => {
                // o core só lê ao ligar: vale da próxima vez que o jogo abrir
                self.video.ps2_bios_intro = !self.video.ps2_bios_intro;
                self.save_video();
                self.status(if self.video.ps2_bios_intro {
                    "A abertura do PS2 aparece da próxima vez que abrir um jogo"
                } else {
                    "Da próxima vez, o jogo abre direto, sem a abertura do PS2"
                });
                self.dirty = true;
            }
            Action::GbaColor => {
                self.video.gba_color = !self.video.gba_color;
                self.core.set_option("mgba_color_correction", gba_color(self.video.gba_color));
                self.save_video();
                self.dirty = true;
            }
            Action::Fullscreen => {
                self.toggle_fullscreen();
                self.dirty = true;
            }
            Action::Resolution => {
                if let Some(c) = self.console {
                    let next = next_resolution(c, self.resolution(c));
                    self.game.resolution = Some(next);
                    self.apply_game_settings(&format!("resolução: {}", resolution_label(c, next)), el);
                }
            }
            Action::Widescreen => {
                self.game.widescreen = Some(!self.game.widescreen.unwrap_or(self.video.widescreen));
                self.apply_game_settings("widescreen", el);
            }
            Action::Compat => {
                let on = self.game.compat != Some(false);
                // ligado é o normal: volta a None para o arquivo do jogo não guardar nada
                self.game.compat = if on { Some(false) } else { None };
                self.apply_game_settings(if on { "ajuste automático desligado" } else { "ajuste automático ligado" }, el);
            }
            Action::Quit => self.quit(el),
        }
    }

    fn menu_nav(&mut self, n: input::Nav, el: &ActiveEventLoop) {
        use input::Nav;
        match n {
            // tela cheia vale com o jogo rodando ou com o menu aberto
            Nav::Fullscreen => return self.act(Action::Fullscreen, el),
            Nav::ShortcutsOn => {
                self.open_menu();
                self.shortcuts = true;
                self.dirty = true;
                return;
            }
            Nav::ShortcutsOff => {
                self.shortcuts = false;
                self.dirty = true;
                return;
            }
            // o input só avisa quando um jogador que estava jogando ficou sem controle
            Nav::PadLost => {
                self.open_menu();
                self.pad_lost = Some(false);
                self.dirty = true;
                return;
            }
            Nav::Joined(p) => {
                self.status(&format!("Controle conectado: jogador {}", p + 1));
                return;
            }
            Nav::PadFound => {
                if self.pad_lost == Some(false) {
                    self.pad_lost = Some(true);
                    self.dirty = true;
                }
                return;
            }
            _ => {}
        }
        if self.pad_lost.is_some() {
            if matches!(n, Nav::Ok | Nav::Back | Nav::Menu) {
                self.close_menu();
            }
            return;
        }
        if self.shortcuts {
            if matches!(n, Nav::Ok | Nav::Back | Nav::Menu) {
                self.shortcuts = false;
                self.dirty = true;
            }
            return;
        }
        if !self.menu.open {
            match n {
                Nav::Menu => self.open_menu(),
                Nav::SaveState => self.save_state(),
                Nav::LoadState => self.load_state(),
                _ => {}
            }
            return;
        }
        if let Some(v) = self.cheevo_view.as_mut() {
            match n {
                Nav::Up | Nav::Down => {
                    if v.step(if n == Nav::Up { -1 } else { 1 }) {
                        self.dirty = true;
                    }
                }
                Nav::Back => {
                    self.cheevo_view = None;
                    self.dirty = true;
                }
                Nav::Menu => self.close_menu(),
                // atalhos de estado só valem com o jogo rodando
                _ => {}
            }
            return;
        }
        match n {
            Nav::Up | Nav::Down => {
                let items = self.items();
                if self.menu.step(&items, if n == Nav::Up { -1 } else { 1 }) {
                    self.dirty = true;
                }
            }
            Nav::Ok => {
                let a = self.items()[self.menu.sel].action;
                self.act(a, el);
            }
            Nav::Left | Nav::Right => {
                match self.items()[self.menu.sel].action {
                    Action::Volume => {
                        let v = self.video.game_volume as i32 + if n == Nav::Right { 10 } else { -10 };
                        self.set_volume((v.clamp(0, 100) / 10 * 10) as u8);
                    }
                    Action::SysVolume => {
                        if let Some(Some(v)) = self.sys_vol {
                            self.set_sys_volume(arkan_library::sysvol::step(v, n == Nav::Right));
                        }
                    }
                    _ => {}
                }
            }
            Nav::Back | Nav::Menu => self.close_menu(),
            _ => {}
        }
    }

    /// Muda o volume do computador (numa thread: o menu não trava enquanto o sistema aplica).
    fn set_sys_volume(&mut self, v: u8) {
        if self.sys_vol == Some(Some(v)) {
            return;
        }
        self.sys_vol = Some(Some(v));
        arkan_library::sysvol::set_async(v);
        self.dirty = true;
    }

    /// Muda o volume do jogo na hora e guarda para os próximos.
    fn set_volume(&mut self, v: u8) {
        if v == self.video.game_volume {
            return;
        }
        self.video.game_volume = v;
        self.audio.set_volume(v);
        self.save_video();
        self.dirty = true;
    }

    fn save_state(&mut self) {
        if self.frames < min_frames_before_state(&self.core) {
            self.status("Espere o jogo terminar de abrir para salvar");
            return;
        }
        match self.core.save_state().and_then(|s| Ok(arkan_library::write_atomic(&self.state_path(), &s)?)) {
            Ok(()) => self.status("Estado salvo"),
            Err(e) => self.status(&format!("Não foi possível salvar: {e}")),
        }
    }

    fn load_state(&mut self) {
        let res = std::fs::read(self.state_path())
            .map_err(arkan_libretro::Error::from)
            .and_then(|s| self.core.load_state(&s));
        match res {
            Ok(()) => self.status("Estado carregado"),
            Err(_) => self.status("Nenhum estado salvo ainda"),
        }
    }

    fn toggle_fullscreen(&mut self) {
        if let Some(w) = &self.window {
            // o estado da janela muda de forma assíncrona (Wayland): guardamos o pedido
            self.video.fullscreen = !self.video.fullscreen;
            set_fullscreen(w, self.video.fullscreen, self.window_geom.is_some());
        }
        self.save_video();
    }

    /// Redesenha o menu e o aviso, se algo mudou.
    fn refresh_overlay(&mut self) {
        if !self.dirty {
            return;
        }
        self.dirty = false;
        let items = if self.menu.open { self.items() } else { vec![] };
        let (Some(r), Some(w)) = (self.renderer.as_mut(), self.window.as_ref()) else { return };
        if !self.menu.open && self.toast.is_none() {
            r.set_overlay(None);
        } else {
            let (cw, ch) = r.size();
            let s = w.scale_factor() as f32;
            let mut c = overlay::Canvas::new(cw, ch);
            if let (true, Some(v)) = (self.menu.open, self.cheevo_view.as_mut()) {
                let now = SystemTime::now();
                let when = |t: i64| {
                    let at = UNIX_EPOCH + Duration::from_secs(t.max(0) as u64);
                    ago(now.duration_since(at).unwrap_or_default())
                };
                menu::draw_cheevos(&mut c, &mut self.fonts, s, v, self.pad_nav, when);
            } else if let Some(back) = self.pad_lost {
                menu::draw_pad_lost(&mut c, &mut self.fonts, s, back);
            } else if self.menu.open {
                menu::draw(&mut c, &mut self.fonts, s, &self.title, &items, self.menu.sel, self.pad_nav, self.battery_seen, &self.pads);
                if self.shortcuts {
                    menu::draw_shortcuts(&mut c, &mut self.fonts, s, self.pad_nav);
                }
            }
            if let Some((msg, _)) = &self.toast {
                menu::toast(&mut c, &mut self.fonts, s, msg);
            }
            r.set_overlay(Some(&c));
        }
        w.request_redraw();
    }

    /// Atalhos do frontend. Retorna `true` se a tecla foi consumida.
    fn hotkey(&mut self, code: KeyCode) -> bool {
        match code {
            KeyCode::Escape | KeyCode::Enter if self.pad_lost.is_some() => self.close_menu(),
            KeyCode::Escape if self.shortcuts => {
                self.shortcuts = false;
                self.dirty = true;
            }
            KeyCode::Escape if self.cheevo_view.is_some() => {
                self.cheevo_view = None;
                self.dirty = true;
            }
            KeyCode::Escape if self.menu.open => self.close_menu(),
            KeyCode::Escape => self.open_menu(),
            KeyCode::F1 => {
                self.open_menu();
                self.shortcuts = true;
                self.dirty = true;
            }
            KeyCode::F2 => self.save_state(),
            KeyCode::F4 => self.load_state(),
            KeyCode::F3 => {
                self.scanlines = !self.scanlines;
                self.save_video();
                self.status(if self.scanlines { "Scanlines ligadas" } else { "Scanlines desligadas" });
            }
            KeyCode::F5 => {
                self.core.reset();
                self.status("Jogo reiniciado");
            }
            KeyCode::F11 => {
                self.toggle_fullscreen();
                self.dirty = true;
            }
            _ => return false,
        }
        true
    }

    fn draw(&mut self) {
        let t0 = Instant::now();
        let (scanlines, filter, post) = (self.scanlines, self.filter(), self.post());
        if let Some(r) = self.renderer.as_mut() {
            if let Err(e) = r.render(scanlines, filter, post) {
                eprintln!("erro ao desenhar: {e:#}");
            }
        }
        if let Some(s) = self.stats.as_mut() {
            s.drawn += 1;
            s.draw += t0.elapsed();
        }
    }

    fn step(&mut self) {
        let t0 = Instant::now();
        self.step_inner();
        let gpu = arkan_libretro::vulkan::take_gpu_wait();
        if let Some(s) = self.stats.as_mut() {
            let d = t0.elapsed();
            // engasgo (mais de 3 frames num só): registra na hora, separando core e GPU
            if d > self.frame_dt * 3 {
                eprintln!(
                    "engasgo: frame {} levou {:.0} ms (core {:.0} ms, esperando a GPU {:.0} ms)",
                    self.frames,
                    d.as_secs_f64() * 1000.0,
                    d.saturating_sub(gpu).as_secs_f64() * 1000.0,
                    gpu.as_secs_f64() * 1000.0
                );
            }
            // diagnóstico: na primeira vez que a GPU segura um frame, grava o estado daquele
            // momento para a cena poder ser repetida sem janela (`--headless --resume`)
            if gpu > Duration::from_millis(25) && !s.diag_saved {
                s.diag_saved = true;
                let p = self.dirs.saves.join(format!("{}.gpu.state", self.stem));
                match self.core.save_state().and_then(|st| Ok(arkan_library::write_atomic(&p, &st)?)) {
                    Ok(()) => eprintln!("estado do engasgo de GPU gravado em {}", p.display()),
                    Err(e) => eprintln!("falha ao gravar o estado do engasgo: {e}"),
                }
            }
            s.frames += 1;
            s.emu += d;
            s.worst = s.worst.max(d);
            if d > self.frame_dt {
                s.slow += 1;
            }
        }
    }

    fn step_inner(&mut self) {
        self.frames += 1;
        if self.next_autosave == 0 {
            self.next_autosave = self.frames + (autosave_every().as_secs_f64() / self.frame_dt.as_secs_f64()) as u64;
        } else if self.frames >= self.next_autosave {
            self.next_autosave = self.frames + (autosave_every().as_secs_f64() / self.frame_dt.as_secs_f64()) as u64;
            self.autosave();
        }
        if self.pending_resume && self.frames > min_frames_before_state(&self.core) {
            self.pending_resume = false;
            let res = std::fs::read(self.auto_state_path()).map_err(arkan_libretro::Error::from).and_then(|s| self.core.load_state(&s));
            match res {
                Ok(()) => self.status("Continuando de onde parou"),
                Err(e) => self.status(&format!("Não deu para continuar: {e}")),
            }
        }
        self.core.set_analog(self.input.analog());
        self.core.run_frame(self.input.state());
        let r = self.core.rumble(0);
        self.set_rumble(r);
        if let Some(c) = self.cheevos.as_mut() {
            c.frame();
        } else if let Some(rom) = self.cheevos_rom.take() {
            self.start_cheevos(&rom);
        }
        if self.core.take_timing_changed() {
            // ex.: jogo PAL (50 fps) depois da BIOS a 59,94: refaz o relógio e o áudio
            let t = self.core.av().timing;
            eprintln!("timing novo: {:.3} fps, {:.0} Hz", t.fps, t.sample_rate);
            self.frame_dt = Duration::from_secs_f64(1.0 / t.fps.max(1.0));
            self.audio = audio::Audio::new(t.sample_rate);
            self.audio.set_volume(self.video.game_volume);
        }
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
    /// Libera a GPU e a janela enquanto o event loop (e a conexão com o Wayland)
    /// ainda existe. Liberar depois faz o driver usar uma conexão já fechada e
    /// derruba o processo ao sair.
    fn exiting(&mut self, _el: &ActiveEventLoop) {
        // Cmd+Q no macOS chega aqui sem passar pelo `quit`: grava os saves mesmo assim.
        self.save_on_exit();
        self.renderer = None;
        self.window = None;
    }

    fn resumed(&mut self, el: &ActiveEventLoop) {
        if self.window.is_some() {
            return;
        }
        let g = self.core.av().geometry;
        // A escala vale sobre a altura "de TV" (~240 linhas): N64 e PS1 declaram 480
        // linhas mesmo quando o jogo usa 240, e a janela ficaria gigante. O PSP declara a
        // resolução interna (até 4× 272): vale a tela do aparelho.
        let lines = if self.console == Some(Console::Psp) {
            272
        } else if g.base_height > 300 {
            g.base_height / 2
        } else {
            g.base_height
        };
        let h = (lines * self.video.scale) as f64;
        let w = (h * g.aspect() as f64).round();
        let mut attrs = Window::default_attributes()
            .with_title(if self.window_geom.is_some() { "Arkan".to_string() } else { format!("Arkan · {}", self.stem) })
            .with_inner_size(LogicalSize::new(w, h))
            .with_fullscreen((self.video.fullscreen && !simple_fs(self.window_geom.is_some())).then_some(Fullscreen::Borderless(None)));
        // aberto pelo app: ocupa o lugar exato da janela do Arkan
        if let Some(g) = self.window_geom {
            attrs = attrs.with_position(winit::dpi::LogicalPosition::new(g.x, g.y)).with_inner_size(LogicalSize::new(g.w, g.h));
            // nasce escondida: o espaço (Space) onde ela aparece é decidido antes de mostrar
            #[cfg(target_os = "macos")]
            {
                attrs = attrs.with_visible(false);
            }
        }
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
        #[cfg(target_os = "macos")]
        if self.window_geom.is_some() {
            join_active_space(&window);
        }
        if self.video.fullscreen && simple_fs(self.window_geom.is_some()) {
            set_fullscreen(&window, true, true);
        }
        #[cfg(target_os = "macos")]
        if self.window_geom.is_some() {
            window.set_visible(true);
            window.focus_window();
        }
        self.window = Some(window);
        self.next_frame = Instant::now();
    }

    fn window_event(&mut self, el: &ActiveEventLoop, _id: WindowId, event: WindowEvent) {
        #[cfg(target_os = "macos")]
        if let (WindowEvent::Focused(f), Some(w)) = (&event, &self.window) {
            if self.video.fullscreen && simple_fs(self.window_geom.is_some()) {
                above_menu_bar(w, *f);
            }
        }
        match event {
            WindowEvent::CloseRequested => self.quit(el),
            WindowEvent::Resized(size) => {
                if let Some(r) = self.renderer.as_mut() {
                    r.resize(size.width, size.height);
                }
                self.dirty = true;
            }
            // Trocou de janela: pausa, como um console faz ao apertar o botão central.
            // (só depois de o jogo ter tido foco: a janela pode abrir atrás do hub)
            WindowEvent::Focused(true) => self.had_focus = true,
            WindowEvent::Focused(false) if self.had_focus => self.open_menu(),
            WindowEvent::KeyboardInput {
                event: KeyEvent { physical_key: PhysicalKey::Code(code), state, repeat, .. },
                ..
            } => {
                let pressed = state == ElementState::Pressed;
                // Cmd+Q: sem ícone no Dock (aberto pelo app) não há menu com "Sair"
                if pressed && code == KeyCode::KeyQ && self.cmd_held {
                    self.quit(el);
                    return;
                }
                if pressed && !repeat && self.hotkey(code) {
                    return;
                }
                if self.menu.open {
                    use input::Nav;
                    let nav = match code {
                        KeyCode::ArrowUp => Some(Nav::Up),
                        KeyCode::ArrowDown => Some(Nav::Down),
                        KeyCode::ArrowLeft => Some(Nav::Left),
                        KeyCode::ArrowRight => Some(Nav::Right),
                        KeyCode::Enter | KeyCode::Space | KeyCode::KeyX if !repeat => Some(Nav::Ok),
                        KeyCode::Backspace | KeyCode::KeyZ if !repeat => Some(Nav::Back),
                        _ => None,
                    };
                    if let (true, Some(n)) = (pressed, nav) {
                        if self.pad_nav {
                            self.pad_nav = false;
                            self.dirty = true;
                        }
                        self.menu_nav(n, el);
                    }
                    return;
                }
                self.input.key(code, pressed);
            }
            WindowEvent::ModifiersChanged(m) => self.cmd_held = m.state().super_key(),
            WindowEvent::CursorMoved { .. } => {
                self.cursor_moved = Instant::now();
                self.set_cursor_hidden(false);
            }
            WindowEvent::RedrawRequested => self.draw(),
            _ => {}
        }
    }

    fn about_to_wait(&mut self, el: &ActiveEventLoop) {
        self.input.poll_gamepads();
        // o Home do controle abre o menu do Arkan, não a Central de Controle do macOS
        #[cfg(feature = "gamepad")]
        if Instant::now() >= self.next_claim {
            self.next_claim = Instant::now() + Duration::from_secs(2);
            arkan_pad::claim_system_buttons();
            self.input.refresh_power();
        }
        for n in self.input.take_nav() {
            // conectar e desconectar não é "usar o controle"
            if !self.pad_nav && !matches!(n, input::Nav::PadLost | input::Nav::PadFound) {
                self.pad_nav = true;
                self.dirty = true;
            }
            self.menu_nav(n, el);
        }
        let now = Instant::now();
        if self.start_hint.is_some_and(|t| now >= t) {
            self.start_hint = None;
            let msg = if self.input.pad_connected() && cfg!(windows) {
                // no Windows o botão central do Xbox fica com o sistema e não chega ao jogo
                "Start + Select abre o menu"
            } else if self.input.pad_connected() {
                "Botão central abre o menu · segure para ver os atalhos"
            } else {
                "Esc abre o menu · F1 mostra os atalhos"
            };
            self.toast = Some((msg.into(), now + Duration::from_secs(5)));
            self.dirty = true;
        }
        if self.quit_at.is_some_and(|t| now >= t) {
            self.quit(el);
            return;
        }
        if self.menu_at.is_some_and(|t| now >= t) {
            self.menu_at = None;
            self.open_menu();
            // ARKAN_MENU_CHEEVOS=1: já entra na lista de conquistas (capturas de tela)
            if std::env::var_os("ARKAN_MENU_CHEEVOS").is_some() {
                self.act(Action::Cheevos, el);
            }
        }
        self.cheevo_events();
        if let Some(v) = self.sys_vol_rx.as_ref().and_then(|rx| rx.try_recv().ok()) {
            self.sys_vol_rx = None;
            self.sys_vol = Some(v);
            self.dirty = true;
        }
        if now >= self.next_battery {
            self.next_battery = now + Duration::from_secs(5);
            self.check_battery();
        }
        if self.toast.as_ref().is_some_and(|(_, until)| now >= *until) {
            self.toast = None;
            self.dirty = true;
        }
        if self.toast.is_none() && !self.menu.open {
            if let Some((msg, dur)) = self.toasts.pop_front() {
                self.toast = Some((msg, now + dur));
                self.dirty = true;
            }
        }
        self.refresh_overlay();
        // tela cheia: esconde o cursor parado; fora dela, sempre à mostra
        let idle = now.duration_since(self.cursor_moved) >= CURSOR_IDLE;
        self.set_cursor_hidden(self.video.fullscreen && idle);
        if now >= self.next_sram_check {
            self.next_sram_check = now + SRAM_EVERY;
            self.flush_sram();
        }
        if self.menu.open {
            // jogo pausado: só acorda para ler o controle
            el.set_control_flow(ControlFlow::WaitUntil(now + Duration::from_millis(16)));
            return;
        }
        // Atraso de 1-2 frames é recuperado emulando a mais; travadas maiores (o core do PS2
        // às vezes leva 50-100 ms num frame, ou a janela foi arrastada) só reiniciam o relógio.
        // Correr atrás delas virava uma rajada de frames acelerados, um soluço mais longo que a
        // própria travada; o áudio se reajusta sozinho (controle de taxa em audio.rs).
        if now > self.next_frame + self.frame_dt * 3 {
            self.next_frame = now;
        }
        let mut ran = 0;
        while now >= self.next_frame && ran < 4 {
            self.step();
            self.next_frame += self.frame_dt;
            ran += 1;
        }
        if let Some(s) = self.stats.as_mut() {
            if ran > 1 {
                s.catchup += ran - 1;
            }
            s.report();
        }
        // Desenha na hora, logo depois de emular. Pedir um redesenho (request_redraw) deixava
        // o macOS juntar vários pedidos num só: o jogo andava a 60 e a tela mostrava 20-30.
        if ran > 0 {
            self.draw();
        }
        el.set_control_flow(ControlFlow::WaitUntil(self.next_frame));
    }
}

/// Nome da resolução interna (a maioria dos jogos de PS2 desenha 448 linhas; os de PS1, 240).
/// Resolução interna em uso: a fixa do ajuste de compatibilidade (ligado), a do jogo, ou a
/// geral do console, no passo que o core aceita.
fn fixed_resolution(c: Console, fix: Option<&arkan_library::compat::Fix>, game: &arkan_library::GameSettings, video: &arkan_library::Video) -> u32 {
    normalize_resolution(c, fix.and_then(|f| f.resolution).or(game.resolution).unwrap_or(video.resolution(c)))
}

fn resolution_label(c: Console, r: u32) -> &'static str {
    match (c, r) {
        (Console::Ps2, 8) => "8× · muito pesado",
        (Console::Ps2, 4) => "4× · acima de 1080p",
        (Console::Ps2, 2) => "2× · ~900p",
        (Console::Ps2, _) => "nativa · 448p",
        (Console::N64, 4) => "4× · 960p, pesado",
        (Console::Psp, 4) => "4× · 1088p",
        (Console::Psp, 3) => "3× · 816p",
        (Console::Psp, 2) => "2× · 544p",
        (Console::Psp, _) => "nativa · 272p",
        (_, 5) => "5× · acima de 1080p",
        (_, 4) => "4× · ~960p",
        (_, 3) => "3× · 720p",
        (_, 2) => "2× · 480p",
        _ => "nativa · 240p",
    }
}

/// Console de um core, pelo nome do arquivo ou o que o core informa.
/// Opções do PS2 que o ajuste "texturas nítidas" troca: filtro anisotrópico 16× (chão e
/// paredes vistos de lado ficam nítidos) e blending de precisão alta (luz, fumaça e
/// transparências mais fiéis). Na cena das orbs do God of War em 2×: 105 → ~95 fps.
fn ps2_quality(on: bool) -> [(&'static str, &'static str); 2] {
    if on {
        [("pcsx2_anisotropic_filtering", "16x"), ("pcsx2_blending_accuracy", "High")]
    } else {
        [("pcsx2_anisotropic_filtering", "disabled"), ("pcsx2_blending_accuracy", "Basic")]
    }
}

/// Valor de `mgba_color_correction`: "GBA" imita a tela do aparelho.
fn gba_color(on: bool) -> &'static str {
    if on { "GBA" } else { "OFF" }
}

fn console_of(core: &str) -> Option<Console> {
    let n = core.to_lowercase();
    let has = |ks: &[&str]| ks.iter().any(|k| n.contains(k));
    if has(&["ppsspp", "psp"]) {
        Some(Console::Psp)
    } else if has(&["pcsx2", "ps2"]) {
        Some(Console::Ps2)
    } else if has(&["swanstation", "duckstation", "psx"]) {
        Some(Console::Ps1)
    } else if has(&["n64", "mupen"]) {
        Some(Console::N64)
    } else if has(&["mgba", "gba"]) {
        Some(Console::Gba)
    } else if has(&["snes", "bsnes"]) {
        Some(Console::Snes)
    } else {
        None
    }
}

/// Medidor de desempenho da janela (`ARKAN_FPS=1`).
struct Stats {
    since: Instant,
    frames: u32,
    drawn: u32,
    /// frames emulados a mais numa volta para alcançar o relógio (jogo atrasado)
    catchup: u32,
    emu: Duration,
    draw: Duration,
    /// frames que levaram mais que o tempo de um frame (engasgos) e o pior deles
    slow: u32,
    worst: Duration,
    /// já gravou o estado do primeiro engasgo de GPU (ver `step`)
    diag_saved: bool,
}

impl Stats {
    fn new() -> Self {
        Stats { since: Instant::now(), frames: 0, drawn: 0, catchup: 0, emu: Duration::ZERO, draw: Duration::ZERO, slow: 0, worst: Duration::ZERO, diag_saved: false }
    }

    fn report(&mut self) {
        let t = self.since.elapsed();
        if t < Duration::from_secs(5) {
            return;
        }
        let secs = t.as_secs_f64();
        let ms = |d: Duration, n: u32| d.as_secs_f64() * 1000.0 / n.max(1) as f64;
        eprintln!(
            "fps: {:.1} emulados, {:.1} desenhados · emular {:.1} ms/frame, desenhar {:.1} ms (inclui esperar a tela) · {} atrasos · {} frames lentos, pior {:.0} ms",
            self.frames as f64 / secs,
            self.drawn as f64 / secs,
            ms(self.emu, self.frames),
            ms(self.draw, self.drawn),
            self.catchup,
            self.slow,
            self.worst.as_secs_f64() * 1000.0
        );
        *self = Stats { diag_saved: self.diag_saved, ..Stats::new() };
    }
}

fn ago(d: Duration) -> String {
    let s = d.as_secs();
    match s {
        0..=59 => "agora".into(),
        60..=3599 => format!("há {} min", s / 60),
        3600..=86399 => format!("há {} h", s / 3600),
        86400..=172799 => "ontem".into(),
        _ => format!("há {} dias", s / 86400),
    }
}

/// "‹ 70% ›" ("mudo" no zero): as setas dizem que ◀ ▶ mudam o valor.
fn volume_label(v: u8) -> String {
    if v == 0 { "‹ mudo ›".into() } else { format!("‹ {v}% ›") }
}
