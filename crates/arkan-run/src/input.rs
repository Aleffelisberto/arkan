//! Teclado (winit) e controles (gilrs) mapeados para o joypad libretro.

use arkan_libretro::joypad as J;
use winit::keyboard::KeyCode;

/// Comandos do controle para o menu do Arkan (não vão para o jogo).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Nav {
    Up,
    Down,
    Ok,
    Back,
    /// Botão central (Guide/PS/Home) ou Start + Select.
    Menu,
}

pub struct Input {
    keys: u16,
    pad: u16,
    nav: Vec<Nav>,
    /// Consoles com analógico (N64): setas e analógico esquerdo viram o analógico
    /// do console, em vez do direcional.
    analog_mode: bool,
    /// Setas (cima, baixo, esquerda, direita) e I/K/J/L (analógico direito) no teclado.
    arrows: [bool; 4],
    ijkl: [bool; 4],
    /// Eixos do controle: esquerdo x/y, direito x/y (-1..1, y para cima).
    axes: [f32; 4],
    #[cfg(feature = "gamepad")]
    gilrs: Option<gilrs::Gilrs>,
}

fn set(bits: &mut u16, button: u32, on: bool) {
    if on {
        *bits |= 1 << button;
    } else {
        *bits &= !(1 << button);
    }
}

fn map_key(code: KeyCode) -> Option<u32> {
    Some(match code {
        KeyCode::ArrowUp => J::UP,
        KeyCode::ArrowDown => J::DOWN,
        KeyCode::ArrowLeft => J::LEFT,
        KeyCode::ArrowRight => J::RIGHT,
        KeyCode::KeyZ => J::B,
        KeyCode::KeyX => J::A,
        KeyCode::KeyA => J::Y,
        KeyCode::KeyS => J::X,
        KeyCode::KeyQ => J::L,
        KeyCode::KeyW => J::R,
        KeyCode::KeyE => J::L2,
        KeyCode::KeyR => J::R2,
        KeyCode::Enter => J::START,
        KeyCode::ShiftRight | KeyCode::Backspace => J::SELECT,
        _ => return None,
    })
}

impl Input {
    pub fn new(analog_mode: bool) -> Self {
        Self {
            keys: 0,
            pad: 0,
            nav: Vec::new(),
            analog_mode,
            arrows: [false; 4],
            ijkl: [false; 4],
            axes: [0.0; 4],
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
        let arrow = [KeyCode::ArrowUp, KeyCode::ArrowDown, KeyCode::ArrowLeft, KeyCode::ArrowRight].iter().position(|k| *k == code);
        if let Some(i) = arrow {
            self.arrows[i] = pressed;
            if self.analog_mode {
                return;
            }
        }
        if let Some(i) = [KeyCode::KeyI, KeyCode::KeyK, KeyCode::KeyJ, KeyCode::KeyL].iter().position(|k| *k == code) {
            self.ijkl[i] = pressed;
            return;
        }
        if let Some(b) = map_key(code) {
            set(&mut self.keys, b, pressed);
        }
    }

    /// Lê os eventos pendentes dos controles. Chamar uma vez por iteração do loop.
    pub fn poll_gamepads(&mut self) {
        #[cfg(feature = "gamepad")]
        if let Some(g) = &mut self.gilrs {
            use gilrs::{Axis, Button, EventType};
            while let Some(ev) = g.next_event() {
                match ev.event {
                    EventType::ButtonPressed(b, _) | EventType::ButtonReleased(b, _) => {
                        let on = matches!(ev.event, EventType::ButtonPressed(..));
                        if on {
                            let select_held = self.pad & (1 << J::SELECT) != 0;
                            let start_held = self.pad & (1 << J::START) != 0;
                            match b {
                                Button::DPadUp => self.nav.push(Nav::Up),
                                Button::DPadDown => self.nav.push(Nav::Down),
                                Button::South => self.nav.push(Nav::Ok),
                                Button::East => self.nav.push(Nav::Back),
                                Button::Mode => self.nav.push(Nav::Menu),
                                Button::Start if select_held => self.nav.push(Nav::Menu),
                                Button::Select if start_held => self.nav.push(Nav::Menu),
                                _ => {}
                            }
                        }
                        let id = match b {
                            Button::South => J::B,
                            Button::East => J::A,
                            Button::West => J::Y,
                            Button::North => J::X,
                            Button::LeftTrigger => J::L,
                            Button::RightTrigger => J::R,
                            Button::LeftTrigger2 => J::L2,
                            Button::RightTrigger2 => J::R2,
                            Button::LeftThumb => J::L3,
                            Button::RightThumb => J::R3,
                            Button::Start => J::START,
                            Button::Select => J::SELECT,
                            Button::DPadUp => J::UP,
                            Button::DPadDown => J::DOWN,
                            Button::DPadLeft => J::LEFT,
                            Button::DPadRight => J::RIGHT,
                            _ => continue,
                        };
                        set(&mut self.pad, id, on);
                    }
                    EventType::AxisChanged(Axis::RightStickX, v, _) => self.axes[2] = v,
                    EventType::AxisChanged(Axis::RightStickY, v, _) => self.axes[3] = v,
                    EventType::AxisChanged(Axis::LeftStickX, v, _) => {
                        self.axes[0] = v;
                        if !self.analog_mode {
                            set(&mut self.pad, J::LEFT, v < -0.5);
                            set(&mut self.pad, J::RIGHT, v > 0.5);
                        }
                    }
                    EventType::AxisChanged(Axis::LeftStickY, v, _) => {
                        self.axes[1] = v;
                        let (was_up, was_down) = (self.pad & (1 << J::UP) != 0, self.pad & (1 << J::DOWN) != 0);
                        if v > 0.5 && !was_up {
                            self.nav.push(Nav::Up);
                        }
                        if v < -0.5 && !was_down {
                            self.nav.push(Nav::Down);
                        }
                        if !self.analog_mode {
                            set(&mut self.pad, J::UP, v > 0.5);
                            set(&mut self.pad, J::DOWN, v < -0.5);
                        }
                    }
                    EventType::Connected => eprintln!("controle conectado: {}", g.gamepad(ev.id).name()),
                    EventType::Disconnected => {
                        eprintln!("controle desconectado");
                        self.pad = 0;
                        self.axes = [0.0; 4];
                    }
                    _ => {}
                }
            }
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
        let dead = |v: f32| if v.abs() < 0.12 { 0.0 } else { v };
        let pick = |pad: (f32, f32), kb: (f32, f32)| if pad != (0.0, 0.0) { pad } else { kb };
        let left_kb = if self.analog_mode { keys(&self.arrows) } else { (0.0, 0.0) };
        let (lx, ly) = pick((dead(self.axes[0]), -dead(self.axes[1])), left_kb);
        let (rx, ry) = pick((dead(self.axes[2]), -dead(self.axes[3])), keys(&self.ijkl));
        let q = |v: f32| (v.clamp(-1.0, 1.0) * MAX) as i16;
        [[q(lx), q(ly), q(rx), q(ry)], [0; 4]]
    }

    /// Estado das portas 1 e 2 (teclado e controle somados na porta 1).
    pub fn state(&self) -> [u16; 2] {
        [self.keys | self.pad, 0]
    }
}
