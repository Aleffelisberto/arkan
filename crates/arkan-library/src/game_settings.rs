//! Ajustes de um jogo só, gravados em `<dados>/games/<jogo>.json` (o nome é o mesmo dos
//! saves). Valem por cima dos ajustes gerais: o que não está aqui segue o geral.
//!
//! A compatibilidade de cada jogo de PS2 (correções de renderização, de CPU) já vem da base
//! do próprio core (GameIndex do PCSX2) e não precisa estar aqui. Aqui fica o que é escolha
//! do jogador: resolução, widescreen e opções extras do core.

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::io;
use std::path::{Path, PathBuf};

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct GameSettings {
    /// Resolução interna, em múltiplos da nativa (os passos de cada console estão em
    /// [`resolution_steps`]); `None` segue o ajuste geral do console. Antes só existia no PS2,
    /// com o nome `ps2_resolution`, que ainda é lido.
    #[serde(skip_serializing_if = "Option::is_none", alias = "ps2_resolution")]
    pub resolution: Option<u32>,
    /// Patch de widescreen (16:9), se a base do core tiver um para o jogo.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub widescreen: Option<bool>,
    /// Opções do core só para este jogo (chave → valor, como em `arkan-run --options`).
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub options: BTreeMap<String, String>,
}

impl GameSettings {
    /// Arquivo do jogo. `stem` é o nome do jogo sem extensão (o mesmo dos saves).
    pub fn path(data: &Path, stem: &str) -> PathBuf {
        // nunca deixa o nome escapar da pasta
        let safe: String = stem.chars().map(|c| if matches!(c, '/' | '\\' | ':' | '\0') { '_' } else { c }).collect();
        let safe = if safe.trim_matches('.').is_empty() { "_".to_string() } else { safe };
        data.join("games").join(format!("{safe}.json"))
    }

    pub fn load(data: &Path, stem: &str) -> Self {
        let mut s: GameSettings = std::fs::read(Self::path(data, stem)).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
        // o passo certo depende do console, que o runtime e o hub conhecem (normalize_resolution)
        s.resolution = s.resolution.map(|r| r.clamp(1, 16));
        s
    }

    /// Grava; sem nenhum ajuste, apaga o arquivo (o jogo volta a seguir o geral).
    pub fn save(&self, data: &Path, stem: &str) -> io::Result<()> {
        let p = Self::path(data, stem);
        if *self == GameSettings::default() {
            return match std::fs::remove_file(&p) {
                Err(e) if e.kind() != io::ErrorKind::NotFound => Err(e),
                _ => Ok(()),
            };
        }
        crate::write_atomic(&p, &serde_json::to_vec_pretty(self).expect("serializa"))
    }
}

/// Opções do core que o Arkan liga sozinho em certos jogos (o jogador ainda pode trocá-las
/// em `options`, que vale por cima). `stem` é o nome do jogo, como em [`GameSettings::path`].
///
/// - God of War: `pcsx2_autoflush_runs` desligada. Com ela ligada, as orbs vermelhas param a
///   GPU centenas de vezes por quadro no MoltenVK (macOS) e caem para ~40 fps; desligada, o
///   quadro sai idêntico pixel a pixel nas cenas medidas. A opção só existe no core compilado
///   por `scripts/build-ps2-core.sh`; o do buildbot a ignora.
/// - Prince of Persia: The Sands of Time: renderizador por software, em 1× e com 6 threads.
///   No renderizador Vulkan, na hora de jogar a tela sai com 40% de blocos embaralhados e o
///   resto rosa (as cenas de vídeo saem certas); acontece também no core do buildbot e nenhum
///   ajuste de hardware do core resolve. Por software a imagem sai certa: em 1× com 6 threads
///   roda a 60 fps no M1, em 2× cai para ~20 fps — por isso a resolução fica presa em 1×.
pub fn builtin_options(stem: &str) -> &'static [(&'static str, &'static str)] {
    let s = stem.to_lowercase();
    if s.starts_with("god of war") {
        &[("pcsx2_autoflush_runs", "disabled")]
    } else if s.starts_with("prince of persia") && s.contains("sands of time") {
        &[
            ("pcsx2_renderer", "Software (SW)"),
            ("pcsx2_upscale_multiplier", "1x (Native)"),
            ("pcsx2_sw_renderer_threads", "6"),
        ]
    } else {
        &[]
    }
}

/// Resoluções internas que o Arkan oferece para cada console (múltiplos da nativa), na ordem
/// em que o menu do jogo as percorre. Vazio: o console não tem ajuste de resolução.
///
/// - PS2 (ParaLLEl PS2): o core só aceita potências de 2; 8× não está no ciclo do menu (pesado
///   demais no M1), mas é aceito se vier do arquivo.
/// - PS1 (SwanStation): qualquer inteiro; 3× é ~720p e 5× passa de 1080p.
/// - N64 (Mupen64Plus-Next, paraLLEl-RDP): 2× é 480p; 4× fica abaixo de 60 fps no M1.
pub fn resolution_steps(console: crate::Console) -> &'static [u32] {
    use crate::Console::*;
    match console {
        Ps2 => &[1, 2, 4],
        Ps1 => &[1, 2, 3, 4, 5],
        N64 => &[1, 2, 4],
        _ => &[],
    }
}

/// O passo válido mais próximo por baixo (pesa menos): o que o core do console aceita.
pub fn normalize_resolution(console: crate::Console, r: u32) -> u32 {
    if matches!(console, crate::Console::Ps2 | crate::Console::N64) {
        // potências de 2 até 8 (8× fica fora do ciclo, mas o core aceita)
        let r = r.clamp(1, 8);
        return 1 << (31 - r.leading_zeros());
    }
    resolution_steps(console).iter().copied().filter(|&s| s <= r.max(1)).max().unwrap_or(1)
}

/// O passo seguinte do ciclo do menu (volta à nativa depois do último).
pub fn next_resolution(console: crate::Console, r: u32) -> u32 {
    let steps = resolution_steps(console);
    steps.iter().copied().find(|&s| s > r).unwrap_or(1)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrip_and_reset() {
        let dir = std::env::temp_dir().join(format!("arkan-gs-{}", std::process::id()));
        let mut s = GameSettings { resolution: Some(3), ..Default::default() };
        s.save(&dir, "God of War (USA)").unwrap();
        assert_eq!(GameSettings::load(&dir, "God of War (USA)").resolution, Some(3));
        // o nome antigo ainda é lido
        std::fs::write(GameSettings::path(&dir, "x"), br#"{"ps2_resolution": 2}"#).unwrap();
        assert_eq!(GameSettings::load(&dir, "x").resolution, Some(2));
        s.resolution = None;
        s.save(&dir, "God of War (USA)").unwrap();
        assert!(!GameSettings::path(&dir, "God of War (USA)").exists());
        assert!(GameSettings::path(&dir, "../x").starts_with(dir.join("games")));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn resolution_steps_per_console() {
        use crate::Console::*;
        assert_eq!(normalize_resolution(Ps2, 3), 2);
        assert_eq!(normalize_resolution(Ps2, 8), 8);
        assert_eq!(normalize_resolution(Ps1, 3), 3);
        assert_eq!(normalize_resolution(Ps1, 9), 5);
        assert_eq!(normalize_resolution(Snes, 4), 1);
        assert_eq!(normalize_resolution(N64, 3), 2);
        assert_eq!(next_resolution(N64, 2), 4);
        assert_eq!(next_resolution(Ps2, 4), 1);
        assert_eq!(next_resolution(Ps2, 8), 1);
        assert_eq!(next_resolution(Ps1, 3), 4);
        assert_eq!(next_resolution(Ps1, 5), 1);
    }

    #[test]
    fn builtin_only_for_listed_games() {
        assert_eq!(builtin_options("God of War II (USA)"), &[("pcsx2_autoflush_runs", "disabled")]);
        assert!(builtin_options("Shadow of the Colossus (USA)").is_empty());
        assert_eq!(builtin_options("Prince of Persia - The Sands of Time")[0], ("pcsx2_renderer", "Software (SW)"));
        assert!(builtin_options("Prince of Persia - Warrior Within (USA)").is_empty());
    }
}
