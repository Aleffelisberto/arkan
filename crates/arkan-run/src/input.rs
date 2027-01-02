//! Teclado (winit) e controles (gilrs) mapeados para o joypad libretro.

use arkan_libretro::joypad as J;
use winit::keyboard::KeyCode;

/// Comandos do controle para o menu do Arkan (não vão para o jogo).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Nav {
    Up,
    Down,
    /// ◀ ▶ no menu: mudam o valor do item (volume)
    Left,
    Right,
    Ok,
    Back,
    /// Botão central (Guide/PS/Home) ou Start + Select.
    Menu,
    /// Select + RB: salva o estado no slot 1 (com o jogo rodando).
    SaveState,
    /// Select + LB: carrega o estado do slot 1.
    LoadState,
    /// Select + Y (botão de cima, △ no PlayStation): entra ou sai da tela cheia.
    Fullscreen,
    /// Botão central segurado: mostra a lista de atalhos (até soltar).
    ShortcutsOn,
    ShortcutsOff,
    /// O último controle desconectou (o jogo pausa e pede para reconectar).
    PadLost,
    /// Um controle conectou.
    PadFound,
    /// Um controle entrou como o jogador `n` (0 = jogador 1), num jogo para mais de um.
    Joined(u8),
}

/// Quanto tempo segurar o botão central para ver os atalhos.
#[cfg(feature = "gamepad")]
const HOLD: std::time::Duration = std::time::Duration::from_millis(600);

/// Como os direcionais do teclado e do controle chegam ao console.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Mode {
    /// Só direcional (SNES, GBA, PS1): o analógico esquerdo também aperta o direcional.
    Digital,
    /// N64: setas e analógico esquerdo viram o analógico do console.
    Analog,
    /// PS2 (DualShock 2): analógicos e direcional separados, como no controle de verdade.
    DualAnalog,
}

pub struct Input {
    /// tecla → botões do joypad (mapeamento do usuário, `controls.json`)
    keymap: Vec<(KeyCode, u32)>,
    /// botão do controle → botões do joypad
    #[cfg(feature = "gamepad")]
    padmap: Vec<(gilrs::Button, u32)>,
    keys: u16,
    /// Controles conectados, cada um com o seu jogador.
    devs: Vec<Dev>,
    /// Quantos jogadores o console aceita (portas que o jogo enxerga).
    players: usize,
    nav: Vec<Nav>,
    mode: Mode,
    /// Setas (cima, baixo, esquerda, direita) e I/K/J/L (analógico direito) no teclado.
    arrows: [bool; 4],
    ijkl: [bool; 4],
    #[cfg(feature = "gamepad")]
    gilrs: Option<gilrs::Gilrs>,
    /// Pro Controller e controles no modo Switch, decodificados pelo `arkan-pad` (macOS).
    #[cfg(feature = "gamepad")]
    switch: Option<std::sync::mpsc::Receiver<arkan_pad::Event>>,
    /// Select e Start segurados nesse controle (para os atalhos).
    #[cfg(feature = "gamepad")]
    switch_held: (bool, bool),
    /// Controle no modo Switch conectado (o arkan-pad não aparece no gilrs).
    #[cfg(feature = "gamepad")]
    switch_on: bool,
    /// Carga do controle no modo Switch (vem no próprio relatório).
    #[cfg(feature = "gamepad")]
    switch_power: Option<arkan_pad::Power>,
    /// Nome dele (o arkan-pad diz ao conectar).
    #[cfg(feature = "gamepad")]
    switch_name: String,
    /// Carga dos controles que o macOS conhece (GameController), lida na thread principal.
    #[cfg(feature = "gamepad")]
    system_power: Vec<(String, arkan_pad::Power)>,
    /// Quando o botão central foi apertado (None: solto) e se já virou "segurado".
    #[cfg(feature = "gamepad")]
    mode_at: Option<std::time::Instant>,
    #[cfg(feature = "gamepad")]
    mode_long: bool,
    /// Vibração pelo force feedback do gilrs (Linux e Windows; no macOS ele não tem).
    #[cfg(all(feature = "gamepad", not(target_os = "macos")))]
    ff: Option<(gilrs::ff::Effect, (u16, u16))>,
}

/// De onde vem um controle: do gilrs ou do leitor próprio do modo Switch (`arkan-pad`, que só
/// lê um controle por vez).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum DevId {
    #[cfg(feature = "gamepad")]
    Gilrs(gilrs::GamepadId),
    #[cfg_attr(not(feature = "gamepad"), allow(dead_code))]
    Switch,
}

/// Um controle conectado: o jogador dele e o que está apertado nele.
struct Dev {
    id: DevId,
    name: String,
    /// Porta do jogador no console (0 = jogador 1).
    port: usize,
    pad: u16,
    /// Eixos: esquerdo x/y, direito x/y (-1..1, y para cima).
    axes: [f32; 4],
    /// Direcional que chega como eixo (hat) em vez de 4 botões (controles HID genéricos, como
    /// o GameSir Nova Lite no modo Android): x e y em -1, 0 ou 1 (y para cima).
    hat: (i8, i8),
    /// Analógico esquerdo usado como cima/baixo no menu (com histerese, à parte do joypad:
    /// no N64 e no PS2 o analógico não aperta o direcional).
    stick_nav: i8,
    /// O mesmo, na horizontal.
    stick_nav_x: i8,
    /// Alguém apertou um botão nele.
    used: bool,
}

/// Porta para um controle novo: a primeira sem controle, ou a do jogador 1 quando todas já têm
/// (num jogo de um jogador, todos os controles mexem no mesmo personagem).
fn free_port(taken: &[usize], players: usize) -> usize {
    (0..players.max(1)).find(|p| !taken.contains(p)).unwrap_or(0)
}

/// Nome curto do controle ("DualSense", "Xbox").
fn short(n: &str) -> String {
    #[cfg(feature = "gamepad")]
    return arkan_pad::short_name(n);
    #[cfg(not(feature = "gamepad"))]
    n.to_string()
}

/// Roda os jogadores entre os controles: o 1 vira 2, o 2 vira 3… e o último vira 1. Só entre
/// as portas que têm controle (ou as duas primeiras, se só uma tem).
fn rotate(ports: &mut [usize], players: usize) {
    let used = ports.iter().max().map_or(0, |m| m + 1).max(2).min(players);
    if used < 2 {
        return;
    }
    for p in ports {
        if *p < used {
            *p = (*p + 1) % used;
        }
    }
}

fn set(bits: &mut u16, button: u32, on: bool) {
    if on {
        *bits |= 1 << button;
    } else {
        *bits &= !(1 << button);
    }
}

/// Botão libretro pelo nome usado no `controls.json`.
fn button_id(name: &str) -> Option<u32> {
    Some(match name {
        "up" => J::UP,
        "down" => J::DOWN,
        "left" => J::LEFT,
        "right" => J::RIGHT,
        "b" => J::B,
        "a" => J::A,
        "y" => J::Y,
        "x" => J::X,
        "l" => J::L,
        "r" => J::R,
        "l2" => J::L2,
        "r2" => J::R2,
        "l3" => J::L3,
        "r3" => J::R3,
        "start" => J::START,
        "select" => J::SELECT,
        _ => return None,
    })
}

/// Teclas que podem ser mapeadas (os nomes do winit são os de `KeyboardEvent.code`).
/// F1–F12 e Esc ficam de fora: são os atalhos do Arkan.
const KEYS: &[KeyCode] = {
    use KeyCode::*;
    &[
        KeyA, KeyB, KeyC, KeyD, KeyE, KeyF, KeyG, KeyH, KeyI, KeyJ, KeyK, KeyL, KeyM, KeyN, KeyO, KeyP, KeyQ, KeyR, KeyS, KeyT, KeyU, KeyV,
        KeyW, KeyX, KeyY, KeyZ, Digit0, Digit1, Digit2, Digit3, Digit4, Digit5, Digit6, Digit7, Digit8, Digit9, ArrowUp, ArrowDown,
        ArrowLeft, ArrowRight, Enter, Space, Backspace, Tab, ShiftLeft, ShiftRight, ControlLeft, ControlRight, AltLeft, AltRight,
        Comma, Period, Slash, Semicolon, Quote, BracketLeft, BracketRight, Minus, Equal, Backquote, Backslash, Numpad0, Numpad1,
        Numpad2, Numpad3, Numpad4, Numpad5, Numpad6, Numpad7, Numpad8, Numpad9, NumpadEnter, NumpadAdd, NumpadSubtract,
        NumpadMultiply, NumpadDivide, NumpadDecimal,
    ]
};

fn key_by_name(name: &str) -> Option<KeyCode> {
    KEYS.iter().copied().find(|k| format!("{k:?}") == name)
}

#[cfg(feature = "gamepad")]
fn pad_by_name(name: &str) -> Option<gilrs::Button> {
    use gilrs::Button::*;
    [
        South, East, West, North, LeftTrigger, RightTrigger, LeftTrigger2, RightTrigger2, LeftThumb, RightThumb, Start, Select, DPadUp,
        DPadDown, DPadLeft, DPadRight, Mode,
    ]
    .into_iter()
    .find(|b| format!("{b:?}") == name)
}

const DPAD: [u32; 4] = [J::UP, J::DOWN, J::LEFT, J::RIGHT];

/// Posição de um eixo do direcional: -1, 0 ou 1.
#[cfg(feature = "gamepad")]
fn hat_dir(v: f32) -> i8 {
    if v > 0.5 {
        1
    } else if v < -0.5 {
        -1
    } else {
        0
    }
}

/// Botões que soltam e apertam quando um eixo do direcional vai de `old` para `new`
/// (`neg` é o lado -1, `pos` o +1).
#[cfg(feature = "gamepad")]
fn hat_changes(old: i8, new: i8, neg: gilrs::Button, pos: gilrs::Button) -> Vec<(gilrs::Button, bool)> {
    let side = |d: i8| if d < 0 { neg } else { pos };
    let mut out = Vec::new();
    if old != new {
        if old != 0 {
            out.push((side(old), false));
        }
        if new != 0 {
            out.push((side(new), true));
        }
    }
    out
}

fn warn_unknown<T>(what: &str, name: &str) -> Option<T> {
    eprintln!("controles: {what} \"{name}\" desconhecido, ignorado");
    None
}

impl Input {
    /// `players`: quantos jogadores o console aceita (1 a [`arkan_libretro::PORTS`]).
    /// `gamesir`: ver [`arkan_library::controls::gamesir_addresses`].
    pub fn new(mode: Mode, players: usize, controls: &arkan_library::controls::Controls, gamesir: Vec<String>) -> Self {
        #[cfg(not(feature = "gamepad"))]
        let _ = gamesir;
        let keymap = controls
            .keyboard
            .iter()
            .filter_map(|(b, k)| Some((key_by_name(k).or_else(|| warn_unknown("tecla", k))?, button_id(b)?)))
            .collect();
        #[cfg(feature = "gamepad")]
        let padmap = controls
            .gamepad
            .iter()
            .filter_map(|(b, p)| Some((pad_by_name(p).or_else(|| warn_unknown("botão", p))?, button_id(b)?)))
            .collect();
        #[allow(unused_mut)] // sem controles, fica vazio
        let mut me = Self {
            keymap,
            #[cfg(feature = "gamepad")]
            padmap,
            keys: 0,
            devs: Vec::new(),
            players: players.clamp(1, arkan_libretro::PORTS),
            nav: Vec::new(),
            mode,
            arrows: [false; 4],
            ijkl: [false; 4],
            #[cfg(all(feature = "gamepad", not(target_os = "macos")))]
            ff: None,
            #[cfg(feature = "gamepad")]
            switch: {
                let (tx, rx) = std::sync::mpsc::channel();
                arkan_pad::spawn(gamesir, move |e| {
                    let _ = tx.send(e);
                });
                Some(rx)
            },
            #[cfg(feature = "gamepad")]
            switch_held: (false, false),
            #[cfg(feature = "gamepad")]
            switch_on: false,
            #[cfg(feature = "gamepad")]
            switch_power: None,
            #[cfg(feature = "gamepad")]
            switch_name: String::new(),
            #[cfg(feature = "gamepad")]
            system_power: Vec::new(),
            #[cfg(feature = "gamepad")]
            mode_at: None,
            #[cfg(feature = "gamepad")]
            mode_long: false,
            #[cfg(feature = "gamepad")]
            gilrs: match gilrs::Gilrs::new() {
                Ok(g) => {
                    for (_, gp) in g.gamepads() {
                        eprintln!("controle: {}", gp.name());
                    }
                    Some(g)
                }
                Err(e) => {
                    eprintln!("controles desativados: {e}");
                    None
                }
            },
        };
        // os controles que já estavam ligados entram na ordem em que o sistema os conhece
        #[cfg(feature = "gamepad")]
        {
            let present: Vec<(gilrs::GamepadId, String)> = me
                .gilrs
                .iter()
                .flat_map(|g| g.gamepads())
                .filter(|(_, gp)| gp.is_connected() && !arkan_pad::ours(gp.vendor_id(), gp.product_id()))
                .map(|(id, gp)| (id, gp.name().to_string()))
                .collect();
            for (id, name) in present {
                me.dev(DevId::Gilrs(id), &name, false);
            }
        }
        me
    }

    /// Índice do controle em `devs`, cadastrando-o (com o próximo jogador livre) se é novo.
    /// `announce`: avisa o jogo de que alguém entrou (conectou com o jogo aberto).
    fn dev(&mut self, id: DevId, name: &str, announce: bool) -> usize {
        if let Some(i) = self.devs.iter().position(|d| d.id == id) {
            return i;
        }
        let taken: Vec<usize> = self.devs.iter().map(|d| d.port).collect();
        let port = free_port(&taken, self.players);
        if self.players > 1 {
            eprintln!("controle {name}: jogador {}", port + 1);
            // o jogador 1 não precisa de aviso (o controle do modo Switch conecta logo depois
            // que o jogo abre, e o aviso aparecia em todo jogo)
            if announce && port > 0 {
                self.nav.push(Nav::Joined(port as u8));
            }
        }
        self.devs.push(Dev {
            id,
            name: name.to_string(),
            port,
            pad: 0,
            axes: [0.0; 4],
            hat: (0, 0),
            stick_nav: 0,
            stick_nav_x: 0,
            used: false,
        });
        self.devs.len() - 1
    }

    /// Quantos jogadores o console aceita.
    pub fn players(&self) -> usize {
        self.players
    }

    /// Controles ligados e o jogador de cada um, na ordem dos jogadores: (jogador, nome curto).
    pub fn lineup(&self) -> Vec<(usize, String)> {
        let mut v: Vec<(usize, String)> = self.devs.iter().map(|d| (d.port, short(&d.name))).collect();
        v.sort_by_key(|(p, _)| *p);
        v
    }

    /// Troca os jogadores entre os controles (o 1 vira 2, o 2 vira 1; com mais, roda).
    pub fn rotate_players(&mut self) {
        let mut ports: Vec<usize> = self.devs.iter().map(|d| d.port).collect();
        rotate(&mut ports, self.players);
        for (d, p) in self.devs.iter_mut().zip(ports) {
            d.port = p;
            // nada fica apertado no jogador antigo
            d.pad = 0;
            d.axes = [0.0; 4];
        }
    }

    pub fn key(&mut self, code: KeyCode, pressed: bool) {
        let buttons: Vec<u32> = self.keymap.iter().filter(|(k, _)| *k == code).map(|(_, b)| *b).collect();
        for b in &buttons {
            // N64: as teclas do direcional movem o analógico do console
            if let Some(i) = DPAD.iter().position(|d| d == b) {
                self.arrows[i] = pressed;
                if self.mode == Mode::Analog {
                    continue;
                }
            }
            set(&mut self.keys, *b, pressed);
        }
        // I J K L: analógico direito, se não estiverem mapeadas para um botão
        if buttons.is_empty() {
            if let Some(i) = [KeyCode::KeyI, KeyCode::KeyK, KeyCode::KeyJ, KeyCode::KeyL].iter().position(|k| *k == code) {
                self.ijkl[i] = pressed;
            }
        }
    }

    /// Vibração pedida pelo core (motor forte, motor fraco), nos controles com force feedback.
    /// No macOS não faz nada: lá a vibração vai pelo `rumble` (HID).
    pub fn rumble(&mut self, s: (u16, u16)) {
        #[cfg(all(feature = "gamepad", not(target_os = "macos")))]
        {
            use gilrs::ff::{BaseEffect, BaseEffectType, EffectBuilder, Repeat, Replay, Ticks};
            if self.ff.as_ref().map(|f| f.1) == Some(s) || (self.ff.is_none() && s == (0, 0)) {
                return;
            }
            // trocar a força é recriar o efeito; o antigo para ao ser descartado
            self.ff = None;
            let Some(g) = &mut self.gilrs else { return };
            if s == (0, 0) {
                return;
            }
            let pads: Vec<_> = g.gamepads().filter(|(_, p)| p.is_ff_supported()).map(|(id, _)| id).collect();
            if pads.is_empty() {
                return;
            }
            let play = Replay { play_for: Ticks::from_ms(1000), ..Default::default() };
            let effect = EffectBuilder::new()
                .add_effect(BaseEffect { kind: BaseEffectType::Strong { magnitude: s.0 }, scheduling: play, ..Default::default() })
                .add_effect(BaseEffect { kind: BaseEffectType::Weak { magnitude: s.1 }, scheduling: play, ..Default::default() })
                .repeat(Repeat::Infinitely)
                .gamepads(&pads)
                .finish(g);
            if let Ok(e) = effect {
                if e.play().is_ok() {
                    self.ff = Some((e, s));
                }
            }
        }
        #[cfg(not(all(feature = "gamepad", not(target_os = "macos"))))]
        let _ = s;
    }

    /// Lê os eventos pendentes dos controles. Chamar uma vez por iteração do loop.
    pub fn poll_gamepads(&mut self) {
        #[cfg(feature = "gamepad")]
        {
            use gilrs::{Axis, Button, EventType};
            // (controle, evento, Select segurado, Start segurado, nome do controle)
            let mut events = Vec::new();
            if let Some(g) = &mut self.gilrs {
                while let Some(ev) = g.next_event() {
                    let gp = g.gamepad(ev.id);
                    // lido pelo arkan-pad (o gilrs decodifica errado): ignora aqui
                    if arkan_pad::ours(gp.vendor_id(), gp.product_id()) {
                        continue;
                    }
                    events.push((ev.id, ev.event, gp.is_pressed(Button::Select), gp.is_pressed(Button::Start), gp.name().to_string()));
                }
            }
            for (id, event, select_held, start_held, name) in events {
                let id = DevId::Gilrs(id);
                if event == EventType::Disconnected {
                    self.pad_lost(id);
                    continue;
                }
                let i = self.dev(id, &name, true);
                match event {
                    EventType::ButtonPressed(b, _) => self.pad_button(i, b, true, select_held, start_held),
                    EventType::ButtonReleased(b, _) => self.pad_button(i, b, false, select_held, start_held),
                    // direcional como eixo: vira os mesmos 4 botões
                    EventType::AxisChanged(Axis::DPadX, v, _) => {
                        let x = hat_dir(v);
                        let old = std::mem::replace(&mut self.devs[i].hat.0, x);
                        for (b, on) in hat_changes(old, x, Button::DPadLeft, Button::DPadRight) {
                            self.pad_button(i, b, on, select_held, start_held);
                        }
                    }
                    EventType::AxisChanged(Axis::DPadY, v, _) => {
                        let y = hat_dir(v);
                        let old = std::mem::replace(&mut self.devs[i].hat.1, y);
                        for (b, on) in hat_changes(old, y, Button::DPadDown, Button::DPadUp) {
                            self.pad_button(i, b, on, select_held, start_held);
                        }
                    }
                    EventType::AxisChanged(a, v, _) => self.pad_axis(i, a, v),
                    EventType::Connected => {
                        eprintln!("controle conectado: {name}");
                        self.nav.push(Nav::PadFound);
                    }
                    _ => {}
                }
            }
            // Pro Controller e modo Switch (macOS), lidos pelo arkan-pad
            let switch: Vec<arkan_pad::Event> = self.switch.as_ref().map(|rx| rx.try_iter().collect()).unwrap_or_default();
            for e in switch {
                match e {
                    arkan_pad::Event::Button(b, on) => {
                        match b {
                            Button::Select => self.switch_held.0 = on,
                            Button::Start => self.switch_held.1 = on,
                            _ => {}
                        }
                        let (select, start) = self.switch_held;
                        let name = self.switch_name.clone();
                        let i = self.dev(DevId::Switch, &name, true);
                        self.pad_button(i, b, on, select, start);
                    }
                    arkan_pad::Event::Axis(a, v) => {
                        let name = self.switch_name.clone();
                        let i = self.dev(DevId::Switch, &name, true);
                        self.pad_axis(i, a, v);
                    }
                    arkan_pad::Event::Connected(name) => {
                        eprintln!("controle conectado: {name}");
                        self.switch_on = true;
                        self.switch_name = name.clone();
                        self.dev(DevId::Switch, &name, true);
                        self.nav.push(Nav::PadFound);
                    }
                    arkan_pad::Event::Power(p) => self.switch_power = Some(p),
                    arkan_pad::Event::Disconnected => {
                        self.switch_held = (false, false);
                        self.switch_on = false;
                        self.switch_power = None;
                        self.pad_lost(DevId::Switch);
                    }
                }
            }
            // botão central ainda apertado depois de HOLD: mostra os atalhos
            if self.mode_at.is_some_and(|t| t.elapsed() >= HOLD) && !self.mode_long {
                self.mode_long = true;
                self.nav.push(Nav::ShortcutsOn);
            }
        }
    }

    /// Relê a carga dos controles que o sistema conhece. Na thread principal (macOS), de tempos
    /// em tempos: junto com `arkan_pad::claim_system_buttons`.
    pub fn refresh_power(&mut self) {
        #[cfg(feature = "gamepad")]
        {
            self.system_power = arkan_pad::system_power();
        }
    }

    /// Carga de cada controle conectado que diz a sua (controle sem informação fica de fora).
    pub fn pad_power(&self) -> Vec<arkan_library::battery::Pad> {
        #[cfg(feature = "gamepad")]
        {
            let mut v: Vec<(String, arkan_pad::Power)> = Vec::new();
            if let Some(g) = &self.gilrs {
                for (_, gp) in g.gamepads() {
                    if gp.is_connected() && !arkan_pad::ours(gp.vendor_id(), gp.product_id()) {
                        v.extend(arkan_pad::Power::from_gilrs(gp.power_info()).map(|p| (gp.name().to_string(), p)));
                    }
                }
            }
            // o Pro Controller aparece também no GameController: quando o macOS já diz a
            // carga, a do relatório seria o mesmo controle de novo
            if self.system_power.is_empty() {
                v.extend(self.switch_power.filter(|_| self.switch_on).map(|p| (self.switch_name.clone(), p)));
            }
            v.extend(self.system_power.iter().cloned());
            v.into_iter()
                .map(|(n, p)| arkan_library::battery::Pad { name: arkan_pad::short_name(&n), pct: p.pct, plugged: p.plugged })
                .collect()
        }
        #[cfg(not(feature = "gamepad"))]
        Vec::new()
    }

    /// Algum controle conectado agora.
    pub fn pad_connected(&self) -> bool {
        #[cfg(feature = "gamepad")]
        {
            let gilrs = self.gilrs.as_ref().is_some_and(|g| {
                g.gamepads().any(|(_, gp)| gp.is_connected() && !arkan_pad::ours(gp.vendor_id(), gp.product_id()))
            });
            gilrs || self.switch_on
        }
        #[cfg(not(feature = "gamepad"))]
        false
    }

    /// Analógicos (y para cima): guarda o valor e, conforme o modo, aperta o direcional.
    #[cfg(feature = "gamepad")]
    fn pad_axis(&mut self, i: usize, a: gilrs::Axis, v: f32) {
        use gilrs::Axis;
        if debug() && v.abs() > 0.5 {
            eprintln!("[pad] eixo {a:?} {v:.2}");
        }
        let mode = self.mode;
        let d = &mut self.devs[i];
        match a {
            Axis::RightStickX => d.axes[2] = v,
            Axis::RightStickY => d.axes[3] = v,
            Axis::LeftStickX => {
                d.axes[0] = v;
                let dir = if v > 0.5 {
                    1
                } else if v < -0.5 {
                    -1
                } else if v.abs() < 0.3 {
                    0
                } else {
                    d.stick_nav_x
                };
                if dir != d.stick_nav_x {
                    match dir {
                        1 => self.nav.push(Nav::Right),
                        -1 => self.nav.push(Nav::Left),
                        _ => {}
                    }
                    d.stick_nav_x = dir;
                }
                if mode == Mode::Digital {
                    set(&mut d.pad, J::LEFT, v < -0.5);
                    set(&mut d.pad, J::RIGHT, v > 0.5);
                }
            }
            Axis::LeftStickY => {
                d.axes[1] = v;
                // Um passo por empurrão: só conta de novo depois de voltar ao centro (< 0,3).
                let dir = if v > 0.5 {
                    1
                } else if v < -0.5 {
                    -1
                } else if v.abs() < 0.3 {
                    0
                } else {
                    d.stick_nav
                };
                if dir != d.stick_nav {
                    match dir {
                        1 => self.nav.push(Nav::Up),
                        -1 => self.nav.push(Nav::Down),
                        _ => {}
                    }
                    d.stick_nav = dir;
                }
                if mode == Mode::Digital {
                    set(&mut d.pad, J::UP, v > 0.5);
                    set(&mut d.pad, J::DOWN, v < -0.5);
                }
            }
            _ => {}
        }
    }

    #[cfg(feature = "gamepad")]
    fn pad_lost(&mut self, id: DevId) {
        self.mode_at = None;
        let Some(i) = self.devs.iter().position(|d| d.id == id) else { return };
        let d = self.devs.remove(i);
        eprintln!("controle desconectado: {}", d.name);
        // pausa só se alguém jogava com ele e o jogador ficou sem controle
        if d.used && !self.devs.iter().any(|o| o.port == d.port) {
            self.nav.push(Nav::PadLost);
        }
    }

    /// Um botão do controle (físico ou do direcional em eixo): menu do Arkan e joypad.
    #[cfg(feature = "gamepad")]
    fn pad_button(&mut self, i: usize, b: gilrs::Button, on: bool, select_held: bool, start_held: bool) {
        use gilrs::Button;
        self.devs[i].used |= on;
        if debug() && on {
            eprintln!("[pad] botão {b:?}");
        }
        if on {
            // Start + Select pelos botões físicos, seja qual for o mapeamento
            match b {
                Button::DPadUp => self.nav.push(Nav::Up),
                Button::DPadDown => self.nav.push(Nav::Down),
                Button::DPadLeft => self.nav.push(Nav::Left),
                Button::DPadRight => self.nav.push(Nav::Right),
                Button::South => self.nav.push(Nav::Ok),
                Button::East => self.nav.push(Nav::Back),
                Button::Mode => {
                    // abre o menu na hora; segurando, mostra os atalhos por cima (poll_gamepads)
                    self.nav.push(Nav::Menu);
                    self.mode_at = Some(std::time::Instant::now());
                    self.mode_long = false;
                }
                Button::Start if select_held => self.nav.push(Nav::Menu),
                Button::Select if start_held => self.nav.push(Nav::Menu),
                Button::RightTrigger if select_held => self.nav.push(Nav::SaveState),
                Button::LeftTrigger if select_held => self.nav.push(Nav::LoadState),
                Button::North if select_held => self.nav.push(Nav::Fullscreen),
                _ => {}
            }
            // o RB/LB/Y do atalho não chega ao jogo
            if select_held && matches!(b, Button::RightTrigger | Button::LeftTrigger | Button::North) {
                return;
            }
        }
        if !on && b == Button::Mode {
            self.mode_at = None;
            if std::mem::take(&mut self.mode_long) {
                self.nav.push(Nav::ShortcutsOff);
            }
        }
        for id in self.padmap.iter().filter(|(p, _)| *p == b).map(|(_, id)| *id).collect::<Vec<_>>() {
            set(&mut self.devs[i].pad, id, on);
        }
    }

    /// Comandos de menu do controle desde a última chamada.
    pub fn take_nav(&mut self) -> Vec<Nav> {
        std::mem::take(&mut self.nav)
    }

    /// Solta todos os botões (ao abrir o menu, nada fica "preso" no jogo).
    pub fn clear(&mut self) {
        self.keys = 0;
        for d in &mut self.devs {
            d.pad = 0;
            d.axes = [0.0; 4];
        }
        self.arrows = [false; 4];
        self.ijkl = [false; 4];
    }

    /// Analógicos de cada porta no formato libretro (-32767..32767, y para baixo).
    /// O controle tem prioridade; sem ele, o teclado empurra o analógico do jogador 1 até o fim.
    pub fn analog(&self) -> [[i16; 4]; arkan_libretro::PORTS] {
        const MAX: f32 = 32767.0;
        let keys = |d: &[bool; 4]| {
            let x = (d[3] as i8 - d[2] as i8) as f32;
            let y = (d[1] as i8 - d[0] as i8) as f32;
            // diagonal com o mesmo alcance de uma direção só
            let n = if x != 0.0 && y != 0.0 { std::f32::consts::FRAC_1_SQRT_2 } else { 1.0 };
            (x * n, y * n)
        };
        let q = |v: f32| (v.clamp(-1.0, 1.0) * MAX) as i16;
        let mut out = [[0; 4]; arkan_libretro::PORTS];
        for (port, o) in out.iter_mut().enumerate() {
            // vários controles no mesmo jogador: vale o primeiro com o analógico fora do centro
            let stick = |a: usize| {
                self.devs.iter().filter(|d| d.port == port).map(|d| dead_zone(d.axes[a], -d.axes[a + 1])).find(|v| *v != (0.0, 0.0))
            };
            let (kl, kr) = match port {
                0 => (if self.mode == Mode::Analog { keys(&self.arrows) } else { (0.0, 0.0) }, keys(&self.ijkl)),
                _ => ((0.0, 0.0), (0.0, 0.0)),
            };
            let (lx, ly) = stick(0).unwrap_or(kl);
            let (rx, ry) = stick(2).unwrap_or(kr);
            *o = [q(lx), q(ly), q(rx), q(ry)];
        }
        out
    }

    /// Botões apertados em cada porta (o teclado é sempre o jogador 1).
    pub fn state(&self) -> [u16; arkan_libretro::PORTS] {
        let mut out = [0; arkan_libretro::PORTS];
        out[0] = self.keys;
        for d in &self.devs {
            out[d.port] |= d.pad;
        }
        out
    }
}

#[cfg(all(test, feature = "gamepad"))]
mod tests {
    use super::*;
    use gilrs::Button::{DPadDown as D, DPadUp as U};

    #[test]
    fn round_dead_zone_keeps_direction() {
        assert_eq!(dead_zone(0.08, 0.08), (0.0, 0.0));
        // diagonal leve continua diagonal (eixo a eixo, os dois 0,1 sumiam)
        let (x, y) = dead_zone(0.1, 0.1);
        assert!(x > 0.0 && (x - y).abs() < 1e-6);
        // sem salto logo depois da zona morta, e a borda chega a 1
        assert!(dead_zone(0.13, 0.0).0 < 0.02);
        assert!((dead_zone(1.0, 0.0).0 - 1.0).abs() < 1e-6);
        let (x, y) = dead_zone(0.72, 0.72);
        assert!((x.hypot(y) - 1.0).abs() < 1e-6);
    }

    #[test]
    fn select_plus_bumpers_are_state_hotkeys() {
        use gilrs::Button::*;
        let mut i = Input::new(super::Mode::Digital, 1, &arkan_library::controls::Controls::default(), Vec::new());
        let d = i.dev(DevId::Switch, "teste", false);
        i.pad_button(d, RightTrigger, true, true, false);
        i.pad_button(d, LeftTrigger, true, true, false);
        assert_eq!(i.take_nav(), vec![Nav::SaveState, Nav::LoadState]);
        // o RB do atalho não chega ao jogo; sem Select, chega
        assert_eq!(i.state()[0], 0);
        i.pad_button(d, RightTrigger, true, false, false);
        assert!(i.take_nav().is_empty());
        assert_ne!(i.state()[0], 0);
    }

    #[test]
    fn select_plus_north_is_fullscreen() {
        use gilrs::Button::*;
        let mut i = Input::new(super::Mode::Digital, 1, &arkan_library::controls::Controls::default(), Vec::new());
        let d = i.dev(DevId::Switch, "teste", false);
        i.pad_button(d, North, true, true, false);
        assert_eq!(i.take_nav(), vec![Nav::Fullscreen]);
        assert_eq!(i.state()[0], 0);
    }

    #[test]
    fn new_pads_take_the_next_free_player() {
        assert_eq!(free_port(&[], 2), 0);
        assert_eq!(free_port(&[0], 2), 1);
        // todos ocupados (ou jogo de um jogador): entra junto com o jogador 1
        assert_eq!(free_port(&[0, 1], 2), 0);
        assert_eq!(free_port(&[0], 1), 0);
        // o jogador 1 saiu: quem chega vira o 1
        assert_eq!(free_port(&[1], 4), 0);
    }

    #[test]
    fn rotating_swaps_players() {
        let mut p = vec![0, 1];
        rotate(&mut p, 2);
        assert_eq!(p, vec![1, 0]);
        let mut p = vec![0, 1, 2];
        rotate(&mut p, 4);
        assert_eq!(p, vec![1, 2, 0]);
        // um controle só: passa a ser o jogador 2 (e volta no próximo)
        let mut p = vec![0];
        rotate(&mut p, 2);
        assert_eq!(p, vec![1]);
        // jogo de um jogador: não muda nada
        let mut p = vec![0, 0];
        rotate(&mut p, 1);
        assert_eq!(p, vec![0, 0]);
    }

    #[test]
    fn each_pad_plays_its_own_player() {
        use gilrs::Button::*;
        let mut i = Input::new(super::Mode::Digital, 2, &arkan_library::controls::Controls::default(), Vec::new());
        i.devs.clear();
        let a = i.dev(DevId::Switch, "um", false);
        // o gilrs não cria id de controle sem controle de verdade: o segundo entra direto
        i.devs.push(Dev { id: DevId::Switch, name: "dois".into(), port: 1, pad: 0, axes: [0.0; 4], hat: (0, 0), stick_nav: 0, stick_nav_x: 0, used: false });
        let b = i.devs.len() - 1;
        i.pad_button(a, South, true, false, false);
        assert_ne!(i.state()[0], 0);
        assert_eq!(i.state()[1], 0);
        i.pad_button(a, South, false, false, false);
        i.pad_button(b, South, true, false, false);
        assert_eq!(i.state()[0], 0);
        assert_ne!(i.state()[1], 0);
        // analógico do jogador 2 só no jogador 2
        i.devs[b].axes = [1.0, 0.0, 0.0, 0.0];
        let an = i.analog();
        assert_eq!(an[0][0], 0);
        assert!(an[1][0] > 30000);
        // trocar: o controle "dois" vira o jogador 1
        i.rotate_players();
        assert_eq!(i.devs[b].port, 0);
        assert_eq!(i.devs[a].port, 1);
    }

    #[test]
    fn hat_axis_becomes_buttons() {
        assert_eq!(hat_dir(1.0), 1);
        assert_eq!(hat_dir(-0.9), -1);
        assert_eq!(hat_dir(0.2), 0);
        assert!(hat_changes(1, 1, D, U).is_empty());
        assert_eq!(hat_changes(0, 1, D, U), vec![(U, true)]);
        assert_eq!(hat_changes(1, 0, D, U), vec![(U, false)]);
        // de cima direto para baixo: solta um e aperta o outro
        assert_eq!(hat_changes(1, -1, D, U), vec![(U, false), (D, true)]);
    }
}

/// `ARKAN_PAD_DEBUG`: mostra no log o que chega do controle.
#[cfg(feature = "gamepad")]
/// Zona morta redonda do analógico, com o resto da volta reescalado: fora dela o valor começa
/// em zero e chega a 1 na borda, sem salto, e a direção é mantida. Eixo a eixo, um empurrão
/// quase na diagonal virava reto e o movimento fino pulava de 0 para 0,12 de uma vez.
fn dead_zone(x: f32, y: f32) -> (f32, f32) {
    const DEAD: f32 = 0.12;
    let r = x.hypot(y);
    if r < DEAD {
        return (0.0, 0.0);
    }
    let k = ((r - DEAD) / (1.0 - DEAD)).min(1.0) / r;
    (x * k, y * k)
}

fn debug() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| std::env::var_os("ARKAN_PAD_DEBUG").is_some())
}
