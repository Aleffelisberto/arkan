//! Mapeamento de botões, gravado em `<dados>/controls.json`. O hub edita na tela de
//! controles; o runtime lê ao abrir o jogo.
//!
//! Os botões são os do joypad libretro (nomes do SNES: B embaixo, A à direita...). Teclas
//! usam os nomes de `KeyboardEvent.code` da web, que são os mesmos do `KeyCode` do winit
//! (`KeyZ`, `ArrowUp`, `Enter`); botões de controle usam os nomes do gilrs (`South`,
//! `LeftTrigger`...).

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

/// Botões do joypad libretro, na ordem em que a tela de controles mostra.
pub const BUTTONS: [&str; 16] = ["up", "down", "left", "right", "b", "a", "y", "x", "l", "r", "l2", "r2", "l3", "r3", "start", "select"];

/// Botões que um controle pode ter (nomes do gilrs).
pub const PAD_BUTTONS: [&str; 17] = [
    "South",
    "East",
    "West",
    "North",
    "LeftTrigger",
    "RightTrigger",
    "LeftTrigger2",
    "RightTrigger2",
    "LeftThumb",
    "RightThumb",
    "Start",
    "Select",
    "DPadUp",
    "DPadDown",
    "DPadLeft",
    "DPadRight",
    "Mode",
];

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Controls {
    /// botão libretro → tecla
    pub keyboard: BTreeMap<String, String>,
    /// botão libretro → botão do controle
    pub gamepad: BTreeMap<String, String>,
}

impl Default for Controls {
    fn default() -> Self {
        let kb = [
            ("up", "ArrowUp"),
            ("down", "ArrowDown"),
            ("left", "ArrowLeft"),
            ("right", "ArrowRight"),
            ("b", "KeyZ"),
            ("a", "KeyX"),
            ("y", "KeyA"),
            ("x", "KeyS"),
            ("l", "KeyQ"),
            ("r", "KeyW"),
            ("l2", "KeyE"),
            ("r2", "KeyR"),
            ("l3", "KeyD"),
            ("r3", "KeyF"),
            ("start", "Enter"),
            ("select", "Backspace"),
        ];
        let pad = [
            ("up", "DPadUp"),
            ("down", "DPadDown"),
            ("left", "DPadLeft"),
            ("right", "DPadRight"),
            ("b", "South"),
            ("a", "East"),
            ("y", "West"),
            ("x", "North"),
            ("l", "LeftTrigger"),
            ("r", "RightTrigger"),
            ("l2", "LeftTrigger2"),
            ("r2", "RightTrigger2"),
            ("l3", "LeftThumb"),
            ("r3", "RightThumb"),
            ("start", "Start"),
            ("select", "Select"),
        ];
        let map = |l: &[(&str, &str)]| l.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect();
        Self { keyboard: map(&kb), gamepad: map(&pad) }
    }
}

/// Endereços Bluetooth dos controles GameSir usados no modo Switch, de `<dados>/gamesir.json`
/// (uma lista de textos). Sem o arquivo, nenhum.
pub fn gamesir_addresses(data: &Path) -> Vec<String> {
    let Ok(b) = std::fs::read(data.join("gamesir.json")) else { return Vec::new() };
    serde_json::from_slice(&b).unwrap_or_else(|e| {
        eprintln!("gamesir.json ignorado: {e}");
        Vec::new()
    })
}

impl Controls {
    pub fn path(data: &Path) -> PathBuf {
        data.join("controls.json")
    }

    /// Lê o arquivo; botões que faltam (ou nomes desconhecidos) ficam no padrão.
    pub fn load(data: &Path) -> Self {
        let mut c: Controls = std::fs::read(Self::path(data)).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
        c.normalize();
        c
    }

    pub fn save(&self, data: &Path) -> std::io::Result<()> {
        crate::write_atomic(&Self::path(data), &serde_json::to_vec_pretty(self).expect("serializa"))
    }

    /// Só botões conhecidos, valores não vazios, e todo botão com alguma tecla/botão.
    pub fn normalize(&mut self) {
        let def = Controls::default();
        for (map, defaults, valid) in [
            (&mut self.keyboard, &def.keyboard, None),
            (&mut self.gamepad, &def.gamepad, Some(&PAD_BUTTONS[..])),
        ] {
            map.retain(|k, v| BUTTONS.contains(&k.as_str()) && !v.is_empty() && valid.is_none_or(|ok| ok.contains(&v.as_str())));
            for (k, v) in defaults {
                map.entry(k.clone()).or_insert_with(|| v.clone());
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fills_missing_and_drops_junk() {
        let mut c = Controls::default();
        c.keyboard.remove("start");
        c.keyboard.insert("turbo".into(), "KeyT".into());
        c.gamepad.insert("a".into(), "NãoExiste".into());
        c.normalize();
        assert_eq!(c.keyboard["start"], "Enter");
        assert!(!c.keyboard.contains_key("turbo"));
        assert_eq!(c.gamepad["a"], "East");
        assert_eq!(c.keyboard.len(), BUTTONS.len());
    }
}
