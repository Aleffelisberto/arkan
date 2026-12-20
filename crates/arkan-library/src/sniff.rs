//! Reconhece um arquivo pelo conteúdo quando o nome não basta, e explica o que não dá para
//! abrir. Sites de jogos entregam de tudo: ROM com extensão genérica (`.bin`, `.rom`), disco
//! solto sem `.cue`, compactado com o nome trocado, download pela metade, jogo de outro
//! console. Em vez de sumir calado, cada caso vira um motivo que o hub mostra.

use crate::Console;

/// Extensões que não dizem o console: o conteúdo decide (cartucho pelo cabeçalho, disco pelo
/// sistema de arquivos).
pub(crate) const AMBIGUOUS: [&str; 4] = ["bin", "img", "mdf", "rom"];

/// Quantos bytes do começo bastam para os cabeçalhos de cartucho (o do SNES fica em 0xFFC0,
/// mais 512 de um cabeçalho de copiadora).
pub(crate) const HEAD: usize = 0x10000 + 512;

/// O que o começo de um arquivo diz.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Cart {
    Ours(Console),
    /// cartucho de um console que o Arkan não tem
    Other(&'static str),
}

/// Cartucho pelo cabeçalho. `None`: não parece cartucho (pode ser disco).
pub(crate) fn cart(h: &[u8]) -> Option<Cart> {
    let at = |i: usize, b: &[u8]| h.get(i..i + b.len()) == Some(b);
    // N64: os 4 primeiros bytes nas três ordens (z64, v64, n64)
    if at(0, &[0x80, 0x37, 0x12, 0x40]) || at(0, &[0x37, 0x80, 0x40, 0x12]) || at(0, &[0x40, 0x12, 0x37, 0x80]) {
        return Some(Cart::Ours(Console::N64));
    }
    // GBA: começo do logo da Nintendo em 0x04 e o valor fixo 0x96 em 0xB2
    if at(4, &[0x24, 0xFF, 0xAE, 0x51]) && h.get(0xB2) == Some(&0x96) {
        return Some(Cart::Ours(Console::Gba));
    }
    if at(0, b"NES\x1a") {
        return Some(Cart::Other("NES"));
    }
    // Game Boy e Game Boy Color: o logo da Nintendo em 0x104
    if at(0x104, &[0xCE, 0xED, 0x66, 0x66]) {
        return Some(Cart::Other("Game Boy"));
    }
    if at(0x100, b"SEGA") {
        return Some(Cart::Other("Mega Drive"));
    }
    if snes(h) {
        return Some(Cart::Ours(Console::Snes));
    }
    None
}

/// SNES: o cabeçalho interno (em 0x7FC0 no LoROM, 0xFFC0 no HiROM, mais 512 se a ROM tiver o
/// cabeçalho de copiadora) traz a soma de verificação e o complemento dela, que somam 0xFFFF,
/// e um modo de mapa conhecido. Os dois juntos quase nunca batem por acaso.
fn snes(h: &[u8]) -> bool {
    for copier in [0usize, 512] {
        for base in [0x7FC0usize, 0xFFC0] {
            let b = base + copier;
            let Some(hdr) = h.get(b..b + 0x20) else { continue };
            let comp = u16::from_le_bytes([hdr[0x1C], hdr[0x1D]]);
            let sum = u16::from_le_bytes([hdr[0x1E], hdr[0x1F]]);
            let map = hdr[0x15] & !0x10; // o bit 4 é só a velocidade (FastROM)
            if comp ^ sum == 0xFFFF && sum != 0 && sum != 0xFFFF && matches!(map, 0x20 | 0x21 | 0x22 | 0x23 | 0x25 | 0x2A) {
                return true;
            }
        }
    }
    false
}

/// Consoles que o Arkan ainda não tem, pela extensão: o arquivo não some sem explicação.
pub(crate) fn other_console(ext: &str) -> Option<&'static str> {
    Some(match ext {
        "nes" | "fds" | "unf" => "NES",
        "gb" | "gbc" | "sgb" => "Game Boy",
        "nds" | "dsi" => "Nintendo DS",
        "3ds" | "cia" | "cci" => "Nintendo 3DS",
        // ".md" fica de fora: é bem mais comum como texto (README.md) do que como jogo
        "gen" | "smd" => "Mega Drive",
        "32x" => "32X",
        "sms" => "Master System",
        "gg" => "Game Gear",
        "pce" | "sgx" => "PC Engine",
        "ngp" | "ngc" => "Neo Geo Pocket",
        "ws" | "wsc" => "WonderSwan",
        "a26" | "a78" => "Atari",
        "lnx" => "Atari Lynx",
        "vb" => "Virtual Boy",
        "gcm" | "gcz" | "rvz" | "wbfs" | "wia" => "GameCube e Wii",
        "wad" => "Wii",
        "nsp" | "xci" | "nsz" => "Nintendo Switch",
        "vpk" => "PS Vita",
        _ => return None,
    })
}

/// Por que um arquivo ficou fora da biblioteca, em palavras de gente.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct Skipped {
    pub path: std::path::PathBuf,
    pub reason: String,
}

/// Programa comum de cada sistema que junta e extrai arquivos divididos.
const UNPACKER: &str = if cfg!(target_os = "macos") {
    "o Keka"
} else if cfg!(windows) {
    "o 7-Zip"
} else {
    "o 7-Zip (p7zip)"
};

const DOWNLOADING: [&str; 6] = ["crdownload", "part", "partial", "download", "opdownload", "tmp"];

/// Casos que o nome já explica: ainda baixando, dividido em partes, .rar, outro console.
/// `name` em minúsculas.
pub(crate) fn by_name(name: &str) -> Option<String> {
    let (stem, ext) = name.rsplit_once('.')?;
    let inner = stem.rsplit_once('.').map(|(_, e)| e).unwrap_or("");
    let gamey = |e: &str| Console::from_ext(e).is_some() || AMBIGUOUS.contains(&e) || matches!(e, "zip" | "7z" | "rar");
    if DOWNLOADING.contains(&ext) && gamey(inner) {
        return Some("ainda está baixando (ou o download parou no meio): espere terminar".into());
    }
    // partes: jogo.7z.001, jogo.zip.002, jogo.z01, jogo.part1.rar, jogo.r00
    let numbered = ext.len() == 3 && ext.chars().all(|c| c.is_ascii_digit()) && matches!(inner, "7z" | "zip" | "rar");
    let zip_part = ext.len() == 3 && ext != "z64" && ext.starts_with('z') && ext[1..].chars().all(|c| c.is_ascii_digit());
    let rar_part = (ext == "rar" && inner.starts_with("part") && inner[4..].chars().all(|c| c.is_ascii_digit()) && inner.len() > 4)
        || (ext.len() == 3 && ext.starts_with('r') && ext[1..].chars().all(|c| c.is_ascii_digit()));
    if numbered || zip_part || rar_part {
        return Some(format!("é uma parte de um arquivo dividido: junte todas as partes num só arquivo ({UNPACKER} faz isso)"));
    }
    if ext == "rar" {
        return Some("arquivos .rar o Arkan ainda não abre: extraia o jogo de dentro dele e deixe na pasta".into());
    }
    other_console(ext).map(|c| format!("é um jogo de {c}, console que o Arkan ainda não tem"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cart_headers() {
        let mut gba = vec![0u8; 0xC0];
        gba[4..8].copy_from_slice(&[0x24, 0xFF, 0xAE, 0x51]);
        gba[0xB2] = 0x96;
        assert_eq!(cart(&gba), Some(Cart::Ours(Console::Gba)));
        assert_eq!(cart(&[0x80, 0x37, 0x12, 0x40, 0, 0]), Some(Cart::Ours(Console::N64)));
        assert_eq!(cart(&[0x37, 0x80, 0x40, 0x12]), Some(Cart::Ours(Console::N64)));
        let mut md = vec![0u8; 0x200];
        md[0x100..0x104].copy_from_slice(b"SEGA");
        assert_eq!(cart(&md), Some(Cart::Other("Mega Drive")));
        assert_eq!(cart(b"NES\x1a\x02\x01"), Some(Cart::Other("NES")));
        assert_eq!(cart(&[0u8; 0x200]), None);
    }

    #[test]
    fn snes_header_with_and_without_copier() {
        let mut rom = vec![0u8; HEAD];
        let b = 0x7FC0;
        rom[b + 0x15] = 0x20; // LoROM
        rom[b + 0x1C..b + 0x1E].copy_from_slice(&0x1234u16.to_le_bytes().map(|x| !x));
        rom[b + 0x1E..b + 0x20].copy_from_slice(&0x1234u16.to_le_bytes());
        assert_eq!(cart(&rom), Some(Cart::Ours(Console::Snes)));
        // o mesmo, 512 bytes para a frente (cabeçalho de copiadora)
        let mut with = vec![0u8; 512];
        with.extend_from_slice(&rom[..HEAD - 512]);
        assert_eq!(cart(&with), Some(Cart::Ours(Console::Snes)));
        // soma que não bate não é SNES
        rom[b + 0x1E] ^= 1;
        assert_eq!(cart(&rom), None);
    }

    #[test]
    fn names_that_explain_themselves() {
        assert!(by_name("pes 2013.zip.crdownload").unwrap().contains("baixando"));
        assert!(by_name("jogo.iso.part").unwrap().contains("baixando"));
        assert!(by_name("jogo.7z.001").unwrap().contains("parte"));
        assert!(by_name("jogo.part2.rar").unwrap().contains("parte"));
        assert!(by_name("jogo.rar").unwrap().contains(".rar"));
        assert!(by_name("mario.nes").unwrap().contains("NES"));
        // nada a dizer: arquivo comum ou jogo que o Arkan abre
        assert_eq!(by_name("foto.jpg"), None);
        assert_eq!(by_name("relatorio.pdf.crdownload"), None);
        assert_eq!(by_name("zelda.z64"), None);
    }
}
