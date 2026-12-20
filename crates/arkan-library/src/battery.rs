//! Bateria do computador, para o menu do jogo, o aviso de bateria fraca e o topo do hub.
//! Lida numa thread a cada minuto: no Mac pelo `pmset`, no Linux pelo /sys e no Windows pelo
//! `GetSystemPowerStatus`.
//! Computador sem bateria (desktop) fica `None` e o menu não mostra nada.

use std::sync::{Arc, Mutex};
use std::time::Duration;

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize)]
pub struct Battery {
    pub pct: u8,
    /// na tomada (carregando ou já cheia)
    pub plugged: bool,
}

/// Carga de um controle (Linux e Windows pelo gilrs; no macOS pelo GameController ou pelo
/// próprio relatório do modo Switch). `pct` falta no controle com fio, que não tem bateria.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize)]
pub struct Pad {
    /// nome curto, para saber qual é qual ("Xbox", "DualSense", "GameSir")
    pub name: String,
    pub pct: Option<u8>,
    /// no cabo: carregando, carregado ou com fio
    pub plugged: bool,
}

impl Pad {
    /// Fraca e fora do cabo.
    pub fn low(&self) -> bool {
        !self.plugged && self.pct.is_some_and(|p| p <= LOW)
    }
}

/// Abaixo disso, e fora da tomada, o Arkan avisa.
pub const LOW: u8 = 20;

pub fn watch() -> Arc<Mutex<Option<Battery>>> {
    let shared = Arc::new(Mutex::new(read()));
    let out = shared.clone();
    if cfg!(any(target_os = "macos", target_os = "linux", windows)) {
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
    #[cfg(windows)]
    {
        #[repr(C)]
        #[derive(Default)]
        struct SystemPowerStatus {
            ac_line_status: u8,
            battery_flag: u8,
            battery_life_percent: u8,
            system_status_flag: u8,
            battery_life_time: u32,
            battery_full_life_time: u32,
        }
        #[link(name = "kernel32")]
        extern "system" {
            fn GetSystemPowerStatus(s: *mut SystemPowerStatus) -> i32;
        }
        let mut st = SystemPowerStatus::default();
        // SAFETY: a estrutura tem o layout de SYSTEM_POWER_STATUS e vive durante a chamada
        if unsafe { GetSystemPowerStatus(&mut st) } == 0 {
            return None;
        }
        // 128: sem bateria (desktop); 255: não sabe. A porcentagem 255 também é "não sabe"
        if st.battery_flag & 128 != 0 || st.battery_flag == 255 || st.battery_life_percent > 100 {
            return None;
        }
        Some(Battery { pct: st.battery_life_percent, plugged: st.ac_line_status == 1 })
    }
    #[cfg(not(any(target_os = "macos", target_os = "linux", windows)))]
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
