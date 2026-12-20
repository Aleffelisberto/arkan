//! Ajustes de compatibilidade que o Arkan liga sozinho em certos jogos: a lista fica em
//! `compat/jogos.toml` (na raiz do repositório), embutida no binário. Cada ajuste traz o
//! motivo, que o jogador vê no menu do jogo e no hub, e pode ser desligado por jogo
//! ([`crate::GameSettings::compat`]).

use crate::Console;
use serde::Deserialize;
use std::collections::BTreeMap;
use std::sync::OnceLock;

const LIST: &str = include_str!("../../../compat/jogos.toml");

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Fix {
    /// Nome do jogo, só para quem lê a lista.
    pub title: String,
    pub console: Console,
    /// Códigos de disco (o id do jogo no hub, ex.: "SLUS-20743").
    #[serde(default)]
    pub serials: Vec<String>,
    /// Começos de nome de arquivo, sem diferença de maiúsculas (quando o código não é conhecido).
    #[serde(default)]
    pub names: Vec<String>,
    /// O que muda, curto: "imagem por software".
    pub fix: String,
    /// Por que, numa frase para o jogador.
    pub reason: String,
    /// Link do bug no emulador.
    #[serde(default)]
    pub issue: Option<String>,
    /// Resolução interna fixa neste jogo.
    #[serde(default)]
    pub resolution: Option<u32>,
    /// Opções do core.
    #[serde(default)]
    pub options: BTreeMap<String, String>,
}

#[derive(Deserialize)]
struct List {
    #[serde(default)]
    jogo: Vec<Fix>,
}

/// Todos os ajustes da lista.
pub fn all() -> &'static [Fix] {
    static FIXES: OnceLock<Vec<Fix>> = OnceLock::new();
    // a lista é testada (`list_parses`): um erro nela não chega a um build
    FIXES.get_or_init(|| toml::from_str::<List>(LIST).map(|l| l.jogo).unwrap_or_default())
}

/// Ajuste de um jogo: pelo código do disco, ou pelo começo do nome do arquivo.
pub fn find(console: Console, serial: Option<&str>, name: &str) -> Option<&'static Fix> {
    let name = name.to_lowercase();
    all().iter().filter(|f| f.console == console).find(|f| {
        serial.is_some_and(|s| f.serials.iter().any(|x| x.eq_ignore_ascii_case(s))) || f.names.iter().any(|n| name.starts_with(&n.to_lowercase()))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn list_parses() {
        let l: List = toml::from_str(LIST).expect("compat/jogos.toml válido");
        assert!(!l.jogo.is_empty());
        for f in &l.jogo {
            assert!(!f.fix.is_empty() && !f.reason.is_empty(), "{}: falta fix ou reason", f.title);
            assert!(!f.serials.is_empty() || !f.names.is_empty(), "{}: sem serials nem names", f.title);
        }
    }

    #[test]
    fn finds_by_serial_or_name() {
        let pop = find(Console::Ps2, Some("SLUS-20743"), "qualquer").expect("PoP pelo código");
        assert_eq!(pop.options.get("pcsx2_renderer").map(String::as_str), Some("Software (SW)"));
        assert_eq!(pop.resolution, Some(1));
        assert!(find(Console::Ps2, None, "Prince of Persia - The Sands of Time").is_some());
        assert!(find(Console::Ps2, None, "Prince of Persia - Warrior Within (USA)").is_none());
        assert!(find(Console::Ps2, None, "God of War II (USA)").is_some());
        assert!(find(Console::Ps2, None, "Shadow of the Colossus (USA)").is_none());
        // o console tem de bater
        assert!(find(Console::Ps1, Some("SLUS-20743"), "x").is_none());
    }
}
