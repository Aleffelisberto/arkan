//! Controles lidos pelo próprio hub (gilrs, o mesmo do runtime), para a interface.
//!
//! O Chrome do macOS só expõe alguns controles à página (um GameSir Nova Lite no modo Android,
//! um "HID gamepad" comum, não aparece em `navigator.getGamepads()`), e quando expõe usa a
//! numeração dele. Lendo aqui, o hub vê os mesmos controles que o jogo, com os mesmos nomes
//! de botão do `controls.json`. A página pergunta o estado em `/api/pad` algumas vezes por
//! segundo e junta com o que o Chrome mostrar.

use std::collections::BTreeSet;
use std::sync::Mutex;
use std::time::Duration;

#[derive(Default)]
struct State {
    /// Botões apertados agora, pelos nomes do gilrs (South, DPadUp, Mode...).
    pressed: BTreeSet<&'static str>,
    /// Analógico esquerdo, y para cima.
    stick: (f32, f32),
    /// Nome do controle conectado, se houver.
    name: Option<String>,
}

static STATE: Mutex<Option<State>> = Mutex::new(None);

fn with<R>(f: impl FnOnce(&mut State) -> R) -> R {
    let mut g = STATE.lock().unwrap_or_else(|e| e.into_inner());
    f(g.get_or_insert_with(State::default))
}

/// Nome do botão como no `controls.json` (o Debug do gilrs), para os que a interface usa.
fn name(b: gilrs::Button) -> Option<&'static str> {
    use gilrs::Button::*;
    Some(match b {
        South => "South",
        East => "East",
        West => "West",
        North => "North",
        LeftTrigger => "LeftTrigger",
        RightTrigger => "RightTrigger",
        LeftTrigger2 => "LeftTrigger2",
        RightTrigger2 => "RightTrigger2",
        Select => "Select",
        Start => "Start",
        Mode => "Mode",
        LeftThumb => "LeftThumb",
        RightThumb => "RightThumb",
        DPadUp => "DPadUp",
        DPadDown => "DPadDown",
        DPadLeft => "DPadLeft",
        DPadRight => "DPadRight",
        _ => return None,
    })
}

/// Lê os controles numa thread própria, para sempre. Sem controle (ou sem suporte no
/// sistema), só registra e sai: a interface continua com teclado e o que o Chrome vir.
pub fn spawn() {
    // Pro Controller e modo Switch (macOS): o gilrs decodifica errado, o arkan-pad lê certo
    arkan_pad::spawn(|e| match e {
        arkan_pad::Event::Button(b, on) => {
            if let Some(n) = name(b) {
                with(|s| if on { s.pressed.insert(n) } else { s.pressed.remove(n) });
            }
        }
        arkan_pad::Event::Axis(gilrs::Axis::LeftStickX, v) => with(|s| s.stick.0 = v),
        arkan_pad::Event::Axis(gilrs::Axis::LeftStickY, v) => with(|s| s.stick.1 = v),
        arkan_pad::Event::Axis(..) => {}
        arkan_pad::Event::Connected(n) => {
            println!("controle conectado: {n}");
            with(|s| s.name = Some(n));
        }
        arkan_pad::Event::Disconnected => {
            println!("controle desconectado");
            with(|s| *s = State::default());
        }
    });
    std::thread::spawn(|| {
        let mut g = match gilrs::Gilrs::new() {
            Ok(g) => g,
            Err(e) => {
                eprintln!("controles no hub desativados: {e}");
                return;
            }
        };
        if let Some((_, gp)) = g.gamepads().find(|(_, gp)| !arkan_pad::ours(gp.vendor_id(), gp.product_id())) {
            let n = gp.name().to_string();
            println!("controle: {n}");
            with(|s| s.name = Some(n));
        }
        loop {
            while let Some(ev) = g.next_event_blocking(Some(Duration::from_millis(500))) {
                use gilrs::{Axis, EventType};
                let gp = g.gamepad(ev.id);
                if arkan_pad::ours(gp.vendor_id(), gp.product_id()) {
                    continue;
                }
                match ev.event {
                    EventType::ButtonPressed(b, _) => {
                        if let Some(n) = name(b) {
                            with(|s| s.pressed.insert(n));
                        }
                    }
                    EventType::ButtonReleased(b, _) => {
                        if let Some(n) = name(b) {
                            with(|s| s.pressed.remove(n));
                        }
                    }
                    // direcional que chega como eixo (controles HID genéricos)
                    EventType::AxisChanged(Axis::DPadX, v, _) => with(|s| hat(s, v, "DPadLeft", "DPadRight")),
                    EventType::AxisChanged(Axis::DPadY, v, _) => with(|s| hat(s, v, "DPadDown", "DPadUp")),
                    EventType::AxisChanged(Axis::LeftStickX, v, _) => with(|s| s.stick.0 = v),
                    EventType::AxisChanged(Axis::LeftStickY, v, _) => with(|s| s.stick.1 = v),
                    EventType::Connected => {
                        let n = g.gamepad(ev.id).name().to_string();
                        println!("controle conectado: {n}");
                        with(|s| s.name = Some(n));
                    }
                    EventType::Disconnected => {
                        println!("controle desconectado");
                        let other = g
                            .gamepads()
                            .find(|(_, gp)| !arkan_pad::ours(gp.vendor_id(), gp.product_id()))
                            .map(|(_, gp)| gp.name().to_string());
                        with(|s| *s = State { name: other, ..State::default() });
                    }
                    _ => {}
                }
            }
        }
    });
}

fn hat(s: &mut State, v: f32, neg: &'static str, pos: &'static str) {
    s.pressed.remove(neg);
    s.pressed.remove(pos);
    if v < -0.5 {
        s.pressed.insert(neg);
    } else if v > 0.5 {
        s.pressed.insert(pos);
    }
}

/// Estado para a página: `{"name", "pressed": [...], "stick": [x, y]}` (y para cima).
pub fn snapshot() -> serde_json::Value {
    with(|s| {
        serde_json::json!({
            "name": s.name,
            "pressed": s.pressed.iter().collect::<Vec<_>>(),
            "stick": [s.stick.0, s.stick.1],
        })
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hat_axis_presses_one_side() {
        let mut s = State::default();
        hat(&mut s, 1.0, "DPadDown", "DPadUp");
        assert_eq!(s.pressed.iter().copied().collect::<Vec<_>>(), ["DPadUp"]);
        hat(&mut s, -1.0, "DPadDown", "DPadUp");
        assert_eq!(s.pressed.iter().copied().collect::<Vec<_>>(), ["DPadDown"]);
        hat(&mut s, 0.0, "DPadDown", "DPadUp");
        assert!(s.pressed.is_empty());
    }
}
