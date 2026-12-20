//! Bateria do computador, para o menu do jogo e o aviso de bateria fraca.
//! Lida numa thread a cada minuto: no Mac pelo `pmset`, no Linux pelo /sys.
//! Computador sem bateria (desktop) fica `None` e o menu não mostra nada.

use std::sync::{Arc, Mutex};
use std::time::Duration;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Battery {
    pub pct: u8,
    /// na tomada (carregando ou já cheia)
    pub plugged: bool,
}

/// Abaixo disso, e fora da tomada, o Arkan avisa.
pub const LOW: u8 = 20;

pub fn watch() -> Arc<Mutex<Option<Battery>>> {
    let shared = Arc::new(Mutex::new(read()));
    let out = shared.clone();
    if cfg!(any(target_os = "macos", target_os = "linux")) {
        std::thread::spawn(move || loop {
            std::thread::sleep(Duration::from_secs(60));
            let b = read();
            if let Ok(mut s) = shared.lock() {
                *s = b;
            }
        });
    }
    out
}

pub fn read() -> Option<Battery> {
    #[cfg(target_os = "macos")]
    {
        let out = std::process::Command::new("pmset").args(["-g", "batt"]).output().ok()?;
        parse_pmset(&String::from_utf8_lossy(&out.stdout))
    }
    #[cfg(target_os = "linux")]
    {
        let dir = std::fs::read_dir("/sys/class/power_supply").ok()?;
        for e in dir.flatten() {
            let p = e.path();
            let kind = std::fs::read_to_string(p.join("type")).unwrap_or_default();
            if kind.trim() != "Battery" {
                continue;
            }
            let pct = std::fs::read_to_string(p.join("capacity")).ok()?.trim().parse().ok()?;
            let status = std::fs::read_to_string(p.join("status")).unwrap_or_default();
            return Some(Battery { pct, plugged: status.trim() != "Discharging" });
        }
        None
    }
    #[cfg(not(any(target_os = "macos", target_os = "linux")))]
    None
}

/// `pmset -g batt`: "Now drawing from 'Battery Power'" e "-InternalBattery-0 (id=…)\t9%; discharging; …".
fn parse_pmset(s: &str) -> Option<Battery> {
    let line = s.lines().find(|l| l.contains("InternalBattery"))?;
    let pct = line.split('\t').nth(1)?.split('%').next()?.trim().parse().ok()?;
    Some(Battery { pct, plugged: !s.contains("'Battery Power'") })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_pmset() {
        let on_battery = "Now drawing from 'Battery Power'\n -InternalBattery-0 (id=28967011)\t9%; discharging; 0:25 remaining present: true\n";
        assert_eq!(parse_pmset(on_battery), Some(Battery { pct: 9, plugged: false }));
        let charging = "Now drawing from 'AC Power'\n -InternalBattery-0 (id=1)\t100%; charged; 0:00 remaining present: true\n";
        assert_eq!(parse_pmset(charging), Some(Battery { pct: 100, plugged: true }));
        assert_eq!(parse_pmset("Now drawing from 'AC Power'\n"), None); // Mac de mesa
    }
}
