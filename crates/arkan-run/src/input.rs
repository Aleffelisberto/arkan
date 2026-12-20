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
    /// Analógico esquerdo usado como cima/baixo no menu (com histerese, à parte do joypad:
    /// no N64 e no PS2 o analógico não aperta o direcional).
    stick_nav: i8,
    /// O mesmo, na horizontal.
    stick_nav_x: i8,
    keys: u16,
    pad: u16,
    nav: Vec<Nav>,
    mode: Mode,
    /// Setas (cima, baixo, esquerda, direita) e I/K/J/L (analógico direito) no teclado.
    arrows: [bool; 4],
    ijkl: [bool; 4],
    /// Eixos do controle: esquerdo x/y, direito x/y (-1..1, y para cima).
    axes: [f32; 4],
    /// Direcional que chega como eixo (hat) em vez de 4 botões (controles HID genéricos, como
    /// o GameSir Nova Lite no modo Android): x e y em -1, 0 ou 1 (y para cima).
    #[cfg(feature = "gamepad")]
    hat: (i8, i8),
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
    /// Algum botão do controle foi apertado nesta sessão.
    pad_used: bool,
    /// Vibração pelo force feedback do gilrs (Linux e Windows; no macOS ele não tem).
    #[cfg(all(feature = "gamepad", not(target_os = "macos")))]
    ff: Option<(gilrs::ff::Effect, (u16, u16))>,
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
    pub fn new(mode: Mode, controls: &arkan_library::controls::Controls) -> Self {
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
        Self {
            keymap,
            #[cfg(feature = "gamepad")]
            padmap,
            stick_nav: 0,
            stick_nav_x: 0,
            keys: 0,
            pad: 0,
            nav: Vec::new(),
            mode,
            arrows: [false; 4],
            ijkl: [false; 4],
            axes: [0.0; 4],
            #[cfg(feature = "gamepad")]
            hat: (0, 0),
            #[cfg(all(feature = "gamepad", not(target_os = "macos")))]
            ff: None,
            #[cfg(feature = "gamepad")]
            switch: {
                let (tx, rx) = std::sync::mpsc::channel();
                arkan_pad::spawn(move |e| {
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
            pad_used: false,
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
            // (evento, Select segurado, Start segurado, nome do controle)
            let mut events = Vec::new();
            if let Some(g) = &mut self.gilrs {
                while let Some(ev) = g.next_event() {
                    let gp = g.gamepad(ev.id);
                    // lido pelo arkan-pad (o gilrs decodifica errado): ignora aqui
                    if arkan_pad::ours(gp.vendor_id(), gp.product_id()) {
                        continue;
                    }
                    events.push((ev.event, gp.is_pressed(Button::Select), gp.is_pressed(Button::Start), gp.name().to_string()));
                }
            }
            for (event, select_held, start_held, name) in events {
                match event {
                    EventType::ButtonPressed(b, _) => self.pad_button(b, true, select_held, start_held),
                    EventType::ButtonReleased(b, _) => self.pad_button(b, false, select_held, start_held),
                    // direcional como eixo: vira os mesmos 4 botões
                    EventType::AxisChanged(Axis::DPadX, v, _) => {
                        let x = hat_dir(v);
                        let old = std::mem::replace(&mut self.hat.0, x);
                        for (b, on) in hat_changes(old, x, Button::DPadLeft, Button::DPadRight) {
                            self.pad_button(b, on, select_held, start_held);
                        }
                    }
                    EventType::AxisChanged(Axis::DPadY, v, _) => {
                        let y = hat_dir(v);
                        let old = std::mem::replace(&mut self.hat.1, y);
                        for (b, on) in hat_changes(old, y, Button::DPadDown, Button::DPadUp) {
                            self.pad_button(b, on, select_held, start_held);
                        }
                    }
                    EventType::AxisChanged(a, v, _) => self.pad_axis(a, v),
                    EventType::Connected => {
                        eprintln!("controle conectado: {name}");
                        self.nav.push(Nav::PadFound);
                    }
                    EventType::Disconnected => self.pad_lost(),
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
                        self.pad_button(b, on, select, start);
                    }
                    arkan_pad::Event::Axis(a, v) => self.pad_axis(a, v),
                    arkan_pad::Event::Connected(name) => {
                        eprintln!("controle conectado: {name}");
                        self.switch_on = true;
                        self.switch_name = name.clone();
                        self.nav.push(Nav::PadFound);
                    }
                    arkan_pad::Event::Power(p) => self.switch_power = Some(p),
                    arkan_pad::Event::Disconnected => {
                        self.switch_held = (false, false);
                        self.switch_on = false;
                        self.switch_power = None;
                        self.pad_lost();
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

    /// Alguém jogou com o controle nesta sessão (não só deixou ele ligado).
    pub fn pad_used(&self) -> bool {
        self.pad_used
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
    fn pad_axis(&mut self, a: gilrs::Axis, v: f32) {
        use gilrs::Axis;
        if debug() && v.abs() > 0.5 {
            eprintln!("[pad] eixo {a:?} {v:.2}");
        }
        match a {
            Axis::RightStickX => self.axes[2] = v,
            Axis::RightStickY => self.axes[3] = v,
            Axis::LeftStickX => {
                self.axes[0] = v;
                let dir = if v > 0.5 {
                    1
                } else if v < -0.5 {
                    -1
                } else if v.abs() < 0.3 {
                    0
                } else {
                    self.stick_nav_x
                };
                if dir != self.stick_nav_x {
                    match dir {
                        1 => self.nav.push(Nav::Right),
                        -1 => self.nav.push(Nav::Left),
                        _ => {}
                    }
                    self.stick_nav_x = dir;
                }
                if self.mode == Mode::Digital {
                    set(&mut self.pad, J::LEFT, v < -0.5);
                    set(&mut self.pad, J::RIGHT, v > 0.5);
                }
            }
            Axis::LeftStickY => {
                self.axes[1] = v;
                // Um passo por empurrão: só conta de novo depois de voltar ao centro (< 0,3).
                let dir = if v > 0.5 {
                    1
                } else if v < -0.5 {
                    -1
                } else if v.abs() < 0.3 {
                    0
                } else {
                    self.stick_nav
                };
                if dir != self.stick_nav {
                    match dir {
                        1 => self.nav.push(Nav::Up),
                        -1 => self.nav.push(Nav::Down),
                        _ => {}
                    }
                    self.stick_nav = dir;
                }
                if self.mode == Mode::Digital {
                    set(&mut self.pad, J::UP, v > 0.5);
                    set(&mut self.pad, J::DOWN, v < -0.5);
                }
            }
            _ => {}
        }
    }

    #[cfg(feature = "gamepad")]
    fn pad_lost(&mut self) {
        eprintln!("controle desconectado");
        self.pad = 0;
        self.axes = [0.0; 4];
        self.hat = (0, 0);
        self.mode_at = None;
        self.nav.push(Nav::PadLost);
    }

    /// Um botão do controle (físico ou do direcional em eixo): menu do Arkan e joypad.
    #[cfg(feature = "gamepad")]
    fn pad_button(&mut self, b: gilrs::Button, on: bool, select_held: bool, start_held: bool) {
        use gilrs::Button;
        self.pad_used |= on;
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
            set(&mut self.pad, id, on);
        }
    }

    /// Comandos de menu do controle desde a última chamada.
    pub fn take_nav(&mut self) -> Vec<Nav> {
        std::mem::take(&mut self.nav)
    }

    /// Solta todos os botões (ao abrir o menu, nada fica "preso" no jogo).
    pub fn clear(&mut self) {
        self.keys = 0;
        self.pad = 0;
        self.arrows = [false; 4];
        self.ijkl = [false; 4];
        self.axes = [0.0; 4];
    }

    /// Analógicos da porta 1 no formato libretro (-32767..32767, y para baixo).
    /// O controle tem prioridade; sem ele, o teclado empurra o analógico até o fim.
    pub fn analog(&self) -> [[i16; 4]; 2] {
        const MAX: f32 = 32767.0;
        let keys = |d: &[bool; 4]| {
            let x = (d[3] as i8 - d[2] as i8) as f32;
            let y = (d[1] as i8 - d[0] as i8) as f32;
            // diagonal com o mesmo alcance de uma direção só
            let n = if x != 0.0 && y != 0.0 { std::f32::consts::FRAC_1_SQRT_2 } else { 1.0 };
            (x * n, y * n)
        };
        let pick = |pad: (f32, f32), kb: (f32, f32)| if pad != (0.0, 0.0) { pad } else { kb };
        let left_kb = if self.mode == Mode::Analog { keys(&self.arrows) } else { (0.0, 0.0) };
        let (lx, ly) = pick(dead_zone(self.axes[0], -self.axes[1]), left_kb);
        let (rx, ry) = pick(dead_zone(self.axes[2], -self.axes[3]), keys(&self.ijkl));
        let q = |v: f32| (v.clamp(-1.0, 1.0) * MAX) as i16;
        [[q(lx), q(ly), q(rx), q(ry)], [0; 4]]
    }

    /// Estado das portas 1 e 2 (teclado e controle somados na porta 1).
    pub fn state(&self) -> [u16; 2] {
        [self.keys | self.pad, 0]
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
        let mut i = Input::new(super::Mode::Digital, &arkan_library::controls::Controls::default());
        i.pad_button(RightTrigger, true, true, false);
        i.pad_button(LeftTrigger, true, true, false);
        assert_eq!(i.take_nav(), vec![Nav::SaveState, Nav::LoadState]);
        // o RB do atalho não chega ao jogo; sem Select, chega
        assert_eq!(i.state()[0], 0);
        i.pad_button(RightTrigger, true, false, false);
        assert!(i.take_nav().is_empty());
        assert_ne!(i.state()[0], 0);
    }

    #[test]
    fn select_plus_north_is_fullscreen() {
        use gilrs::Button::*;
        let mut i = Input::new(super::Mode::Digital, &arkan_library::controls::Controls::default());
        i.pad_button(North, true, true, false);
        assert_eq!(i.take_nav(), vec![Nav::Fullscreen]);
        assert_eq!(i.state()[0], 0);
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
