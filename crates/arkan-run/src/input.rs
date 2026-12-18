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
        KeyCode::Enter => J::START,
        KeyCode::ShiftRight | KeyCode::Backspace => J::SELECT,
        _ => return None,
    })
}

impl Input {
    pub fn new() -> Self {
        Self {
            keys: 0,
            pad: 0,
            nav: Vec::new(),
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
                    EventType::AxisChanged(Axis::LeftStickX, v, _) => {
                        set(&mut self.pad, J::LEFT, v < -0.5);
                        set(&mut self.pad, J::RIGHT, v > 0.5);
                    }
                    EventType::AxisChanged(Axis::LeftStickY, v, _) => {
                        let (was_up, was_down) = (self.pad & (1 << J::UP) != 0, self.pad & (1 << J::DOWN) != 0);
                        if v > 0.5 && !was_up {
                            self.nav.push(Nav::Up);
                        }
                        if v < -0.5 && !was_down {
                            self.nav.push(Nav::Down);
                        }
                        set(&mut self.pad, J::UP, v > 0.5);
                        set(&mut self.pad, J::DOWN, v < -0.5);
                    }
                    EventType::Connected => eprintln!("controle conectado: {}", g.gamepad(ev.id).name()),
                    EventType::Disconnected => {
                        eprintln!("controle desconectado");
                        self.pad = 0;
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
    }

    /// Estado das portas 1 e 2 (teclado e controle somados na porta 1).
    pub fn state(&self) -> [u16; 2] {
        [self.keys | self.pad, 0]
    }
}
