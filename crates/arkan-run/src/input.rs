//! Teclado (winit) e controles (gilrs) mapeados para o joypad libretro.

use arkan_libretro::joypad as J;
use winit::keyboard::KeyCode;

pub struct Input {
    keys: u16,
    pad: u16,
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

    /// Estado das portas 1 e 2 (teclado e controle somados na porta 1).
    pub fn state(&self) -> [u16; 2] {
        [self.keys | self.pad, 0]
    }
}
