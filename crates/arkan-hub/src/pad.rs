//! Controles lidos pelo próprio hub (gilrs, o mesmo do runtime), para a interface.
//!
//! O Chrome do macOS só expõe alguns controles à página (um GameSir Nova Lite no modo Android,
//! um "HID gamepad" comum, não aparece em `navigator.getGamepads()`), e quando expõe usa a
//! numeração dele. Lendo aqui, o hub vê os mesmos controles que o jogo, com os mesmos nomes
//! de botão do `controls.json`. A página pergunta o estado em `/api/pad` algumas vezes por
//! segundo e junta com o que o Chrome mostrar.

use std::collections::BTreeSet;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Condvar, Mutex};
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

/// Carga dos controles, de duas fontes: o gilrs (Linux e Windows) e o relatório do modo Switch.
/// No Mac, o app lê o GameController (aqui não dá: o hub não é um app com janela) e entrega
/// direto à página.
#[derive(Default)]
struct Powers {
    gilrs: Vec<(String, arkan_pad::Power)>,
    switch: Option<(String, arkan_pad::Power)>,
    /// nome do controle no modo Switch, que chega antes da carga
    switch_name: String,
}

static POWER: Mutex<Powers> = Mutex::new(Powers { gilrs: Vec::new(), switch: None, switch_name: String::new() });

fn powers() -> std::sync::MutexGuard<'static, Powers> {
    POWER.lock().unwrap_or_else(|e| e.into_inner())
}

/// Carga de cada controle que diz a sua, para o topo do hub.
pub fn power() -> Vec<arkan_library::battery::Pad> {
    let p = powers();
    p.gilrs
        .iter()
        .chain(&p.switch)
        .map(|(n, p)| arkan_library::battery::Pad { name: arkan_pad::short_name(n), pct: p.pct, plugged: p.plugged })
        .collect()
}

/// Conta as mudanças: a página espera a próxima (`wait`) em vez de perguntar sem parar.
static SEQ: AtomicU64 = AtomicU64::new(0);
static CHANGED: Condvar = Condvar::new();

/// Muda o estado e acorda quem está esperando por mudança.
fn with<R>(f: impl FnOnce(&mut State) -> R) -> R {
    let mut g = STATE.lock().unwrap_or_else(|e| e.into_inner());
    let r = f(g.get_or_insert_with(State::default));
    SEQ.fetch_add(1, Ordering::SeqCst);
    CHANGED.notify_all();
    r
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
pub fn spawn(gamesir: Vec<String>) {
    // Pro Controller e modo Switch (macOS): o gilrs decodifica errado, o arkan-pad lê certo
    arkan_pad::spawn(gamesir, |e| match e {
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
            powers().switch_name = n.clone();
            with(|s| s.name = Some(n));
        }
        arkan_pad::Event::Power(p) => {
            let mut g = powers();
            g.switch = Some((g.switch_name.clone(), p));
        }
        arkan_pad::Event::Disconnected => {
            println!("controle desconectado");
            powers().switch = None;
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
        let mut next_power = std::time::Instant::now();
        loop {
            // a carga muda devagar: relida a cada 5 s (no macOS o gilrs não sabe e fica vazio)
            if std::time::Instant::now() >= next_power {
                next_power = std::time::Instant::now() + Duration::from_secs(5);
                powers().gilrs = g
                    .gamepads()
                    .filter(|(_, gp)| gp.is_connected() && !arkan_pad::ours(gp.vendor_id(), gp.product_id()))
                    .filter_map(|(_, gp)| arkan_pad::Power::from_gilrs(gp.power_info()).map(|p| (gp.name().to_string(), p)))
                    .collect();
            }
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

fn json(s: &State) -> serde_json::Value {
    serde_json::json!({
        "name": s.name,
        "pressed": s.pressed.iter().collect::<Vec<_>>(),
        "stick": [s.stick.0, s.stick.1],
        "seq": SEQ.load(Ordering::SeqCst),
    })
}

/// Estado para a página: `{"name", "pressed": [...], "stick": [x, y], "seq"}` (y para cima).
pub fn snapshot() -> serde_json::Value {
    let mut g = STATE.lock().unwrap_or_else(|e| e.into_inner());
    json(g.get_or_insert_with(State::default))
}

/// Espera o estado mudar depois de `since` (ou o tempo acabar) e devolve o estado. A página
/// pede de novo logo em seguida: o aperto chega assim que acontece, sem a espera de uma
/// pergunta a cada tantos milissegundos.
pub fn wait(since: u64, timeout: Duration) -> serde_json::Value {
    let g = STATE.lock().unwrap_or_else(|e| e.into_inner());
    let (mut g, _) = CHANGED
        .wait_timeout_while(g, timeout, |_| SEQ.load(Ordering::SeqCst) <= since)
        .unwrap_or_else(|e| e.into_inner());
    json(g.get_or_insert_with(State::default))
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
