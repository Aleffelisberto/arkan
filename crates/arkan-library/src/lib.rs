//! Biblioteca de jogos do Arkan.
//!
//! - [`scan`] percorre as pastas do usuário e devolve os jogos encontrados,
//!   inclusive os que estão dentro de `.zip`;
//! - cada jogo é identificado pelo CRC32 do conteúdo (o mesmo das DATs
//!   No-Intro), não pelo nome do arquivo;
//! - [`materialize`] extrai o jogo de um `.zip` para a pasta de cache quando o
//!   core precisa de um arquivo de verdade no disco.

use serde::Serialize;
use std::fs::File;
use std::io::{self, Read};
use std::path::{Path, PathBuf};

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("{0}")]
    Io(#[from] io::Error),
    #[error("zip inválido: {0}")]
    Zip(#[from] zip::result::ZipError),
    #[error("nenhum jogo compatível dentro de {0}")]
    EmptyArchive(PathBuf),
}

pub type Result<T> = std::result::Result<T, Error>;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub enum Console {
    #[serde(rename = "SNES")]
    Snes,
    #[serde(rename = "PS1")]
    Ps1,
    #[serde(rename = "N64")]
    N64,
    #[serde(rename = "GBA")]
    Gba,
}

impl Console {
    /// Console de um arquivo pela extensão (sem o ponto, minúscula).
    pub fn from_ext(ext: &str) -> Option<Self> {
        match ext {
            "sfc" | "smc" => Some(Self::Snes),
            "cue" | "chd" | "pbp" => Some(Self::Ps1),
            "z64" | "n64" | "v64" => Some(Self::N64),
            "gba" => Some(Self::Gba),
            _ => None,
        }
    }

    /// Nome da pasta do sistema em libretro-thumbnails.
    pub fn thumbnails_system(self) -> &'static str {
        match self {
            Self::Snes => "Nintendo - Super Nintendo Entertainment System",
            Self::Ps1 => "Sony - PlayStation",
            Self::N64 => "Nintendo - Nintendo 64",
            Self::Gba => "Nintendo - Game Boy Advance",
        }
    }
}

/// CRC32 do conteúdo como nas DATs do No-Intro: SNES sem o cabeçalho de copiadora
/// de 512 bytes; N64 na ordem de bytes "big-endian" (.z64), seja qual for o arquivo.
fn content_crc(console: Console, buf: &mut [u8]) -> String {
    let data: &[u8] = match console {
        Console::Snes if buf.len() % 1024 == 512 => &buf[512..],
        Console::N64 => {
            n64_to_z64(buf);
            buf
        }
        _ => buf,
    };
    format!("{:08x}", crc32fast::hash(data))
}

/// Converte uma ROM de N64 para a ordem .z64 (no lugar), pelos 4 primeiros bytes.
fn n64_to_z64(buf: &mut [u8]) {
    match buf.get(..4) {
        // .v64: pares de bytes trocados
        Some([0x37, 0x80, 0x40, 0x12]) => buf.chunks_exact_mut(2).for_each(|c| c.swap(0, 1)),
        // .n64: palavras de 32 bits invertidas
        Some([0x40, 0x12, 0x37, 0x80]) => buf.chunks_exact_mut(4).for_each(|c| c.reverse()),
        _ => {}
    }
}

#[derive(Clone, Debug, Serialize)]
pub struct Game {
    /// CRC32 do conteúdo em hexadecimal (sem o cabeçalho de copiadora do SNES).
    pub id: String,
    /// Nome no estilo No-Intro, tirado do arquivo (ex.: "Legend of Zelda, The - A Link to the Past (USA)").
    pub name: String,
    /// Nome para mostrar (ex.: "The Legend of Zelda: A Link to the Past").
    pub title: String,
    /// Região, se o nome tiver uma (ex.: "USA").
    pub region: Option<String>,
    pub console: Console,
    /// Arquivo no disco (o `.zip`, se o jogo estiver dentro de um).
    pub path: PathBuf,
    /// Nome do arquivo dentro do `.zip`, se for o caso.
    pub inner: Option<String>,
    pub size: u64,
}

/// Percorre as pastas (até 4 níveis) e devolve os jogos, sem repetir o mesmo CRC.
pub fn scan(folders: &[PathBuf]) -> Vec<Game> {
    let mut out: Vec<Game> = Vec::new();
    for f in folders {
        walk(f, 0, &mut out);
    }
    out.sort_by(|a, b| a.title.to_lowercase().cmp(&b.title.to_lowercase()));
    out.dedup_by(|a, b| a.id == b.id);
    out
}

fn walk(dir: &Path, depth: u32, out: &mut Vec<Game>) {
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    for e in rd.flatten() {
        let p = e.path();
        let name = e.file_name().to_string_lossy().into_owned();
        if name.starts_with('.') {
            continue;
        }
        if p.is_dir() {
            if depth < 4 {
                walk(&p, depth + 1, out);
            }
            continue;
        }
        if let Ok(Some(g)) = identify(&p) {
            out.push(g);
        }
    }
}

fn ext_of(p: &Path) -> String {
    p.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default()
}

fn stem_of(name: &str) -> &str {
    name.rsplit_once('.').map(|(s, _)| s).unwrap_or(name)
}

/// Identifica um arquivo. `Ok(None)` quando não é jogo de um console suportado.
pub fn identify(path: &Path) -> Result<Option<Game>> {
    let ext = ext_of(path);
    if ext == "zip" {
        let mut z = zip::ZipArchive::new(File::open(path)?)?;
        for i in 0..z.len() {
            let f = z.by_index_raw(i)?;
            let inner = f.name().to_string();
            let iext = inner.rsplit_once('.').map(|(_, e)| e.to_lowercase()).unwrap_or_default();
            let Some(console) = Console::from_ext(&iext) else { continue };
            if console == Console::Ps1 {
                drop(f);
                return Ok(Some(ps1_in_zip(&mut z, path, &inner)?));
            }
            let size = f.size();
            // Só lê o arquivo quando o CRC do zip não serve (cabeçalho do SNES, N64 fora de ordem).
            let id = if (console == Console::Snes && size % 1024 == 512) || console == Console::N64 {
                drop(f);
                let mut buf = Vec::with_capacity(size as usize);
                z.by_index(i)?.read_to_end(&mut buf)?;
                content_crc(console, &mut buf)
            } else {
                format!("{:08x}", f.crc32())
            };
            let base = Path::new(&inner).file_name().map(|s| s.to_string_lossy().into_owned()).unwrap_or(inner.clone());
            return Ok(Some(make_game(id, stem_of(&base), console, path, Some(inner), size)));
        }
        return Ok(None);
    }
    let Some(console) = Console::from_ext(&ext) else { return Ok(None) };
    let size = std::fs::metadata(path)?.len();
    let id = match console {
        Console::Snes | Console::N64 | Console::Gba => content_crc(console, &mut std::fs::read(path)?),
        // Discos grandes: por enquanto o "id" é o CRC do caminho; o hash de verdade
        // (das faixas, como no Redump) entra junto com o core de PS1.
        Console::Ps1 => format!("p{:08x}", crc32fast::hash(path.to_string_lossy().as_bytes())),
    };
    let fname = path.file_name().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    Ok(Some(make_game(id, stem_of(&fname), console, path, None, size)))
}

/// PS1 dentro de um .zip (ex.: .cue + .bin). O id é o CRC32 da maior faixa, que o
/// zip já guarda no cabeçalho e é o mesmo das DATs do Redump: não precisa ler o disco.
fn ps1_in_zip(z: &mut zip::ZipArchive<File>, path: &Path, entry: &str) -> Result<Game> {
    let (mut total, mut best) = (0u64, (0u64, 0u32));
    for i in 0..z.len() {
        let f = z.by_index_raw(i)?;
        total += f.size();
        if f.size() > best.0 {
            best = (f.size(), f.crc32());
        }
    }
    let base = Path::new(entry).file_name().map(|s| s.to_string_lossy().into_owned()).unwrap_or(entry.to_string());
    Ok(make_game(format!("{:08x}", best.1), stem_of(&base), Console::Ps1, path, Some(entry.to_string()), total))
}

fn make_game(id: String, name: &str, console: Console, path: &Path, inner: Option<String>, size: u64) -> Game {
    // Arquivos baixados às vezes trocam ":" por "_" no nome; desfaz para casar com o No-Intro.
    let name = good_to_no_intro(&name.replace("_ ", " - "));
    let (title, region) = display_title(&name);
    Game { id, name, title, region, console, path: path.to_path_buf(), inner, size }
}

/// Nomes no estilo GoodTools ("Jogo (U) (V1.2) [!]") para o No-Intro ("Jogo (USA) (Rev 2)"),
/// que é como as capas e o RetroAchievements conhecem os jogos.
fn good_to_no_intro(name: &str) -> String {
    let mut out = String::new();
    let mut rest = name.trim();
    let base_end = [rest.find(" ("), rest.find(" [")].into_iter().flatten().min().unwrap_or(rest.len());
    out.push_str(&rest[..base_end]);
    rest = &rest[base_end..];
    for tag in rest.split_inclusive([')', ']']).map(str::trim).filter(|t| !t.is_empty()) {
        if tag.starts_with('[') {
            continue; // [!], [b1], [h1C]...: marcas de dump do GoodTools
        }
        let inner = tag.trim_start_matches('(').trim_end_matches(')');
        let region = match inner {
            "U" => Some("USA"),
            "E" => Some("Europe"),
            "J" => Some("Japan"),
            "B" => Some("Brazil"),
            "JU" | "UJ" => Some("Japan, USA"),
            "UE" | "EU" => Some("USA, Europe"),
            "W" => Some("World"),
            _ => None,
        };
        let rev = inner.strip_prefix('V').and_then(|v| v.split_once('.')).and_then(|(maj, min)| {
            (maj == "1" && min.len() == 1).then(|| min.parse::<u8>().ok()).flatten()
        });
        out.push_str(" (");
        match (region, rev) {
            (Some(r), _) => out.push_str(r),
            (None, Some(0)) => {
                out.truncate(out.len() - 2);
                continue;
            }
            (None, Some(n)) => out.push_str(&format!("Rev {n}")),
            _ => out.push_str(inner),
        }
        out.push(')');
    }
    out
}

/// "Legend of Zelda, The - A Link to the Past (USA) (Rev 1)" →
/// ("The Legend of Zelda: A Link to the Past", Some("USA")).
pub fn display_title(name: &str) -> (String, Option<String>) {
    let (base, tags) = match name.find(" (") {
        Some(i) => (&name[..i], &name[i..]),
        None => (name, ""),
    };
    let region = tags
        .split(['(', ')'])
        .map(str::trim)
        .find(|t| ["USA", "Europe", "Japan", "Brazil", "World", "USA, Europe", "Japan, USA"].contains(t))
        .map(str::to_string);
    let mut parts = base.splitn(2, " - ");
    let main = parts.next().unwrap_or(base);
    let sub = parts.next();
    let main = ["The", "A", "An"]
        .iter()
        .find_map(|art| main.strip_suffix(&format!(", {art}")).map(|m| format!("{art} {m}")))
        .unwrap_or_else(|| main.to_string());
    let title = match sub {
        Some(s) => format!("{main}: {s}"),
        None => main,
    };
    (title, region)
}

/// Nome do arquivo de imagem em libretro-thumbnails (eles trocam &*/:`<>?\| por "_").
pub fn thumbnail_name(name: &str) -> String {
    name.chars().map(|c| if "&*/:`<>?\\|".contains(c) { '_' } else { c }).collect()
}

/// Caminho de arquivo que o core consegue abrir: o próprio arquivo, ou o jogo
/// extraído do `.zip` para `cache_dir` (reaproveitado nas próximas vezes).
pub fn materialize(path: &Path, cache_dir: &Path) -> Result<PathBuf> {
    if ext_of(path) != "zip" {
        return Ok(path.to_path_buf());
    }
    let mut z = zip::ZipArchive::new(File::open(path)?)?;
    for i in 0..z.len() {
        let mut f = z.by_index(i)?;
        let inner = f.name().to_string();
        let base = Path::new(&inner).file_name().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
        let iext = base.rsplit_once('.').map(|(_, e)| e.to_lowercase()).unwrap_or_default();
        match Console::from_ext(&iext) {
            Some(Console::Snes | Console::N64 | Console::Gba) => {}
            Some(Console::Ps1) => {
                drop(f);
                return extract_all(&mut z, path, cache_dir, &base);
            }
            None => continue,
        }
        std::fs::create_dir_all(cache_dir)?;
        let out = cache_dir.join(&base);
        if out.metadata().map(|m| m.len() == f.size()).unwrap_or(false) {
            return Ok(out);
        }
        let tmp = out.with_extension("part");
        io::copy(&mut f, &mut File::create(&tmp)?)?;
        std::fs::rename(&tmp, &out)?;
        return Ok(out);
    }
    Err(Error::EmptyArchive(path.to_path_buf()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn titles() {
        assert_eq!(
            display_title("Legend of Zelda, The - A Link to the Past (USA)"),
            ("The Legend of Zelda: A Link to the Past".into(), Some("USA".into()))
        );
        assert_eq!(display_title("Super Metroid (Japan, USA) (En,Ja)").0, "Super Metroid");
        assert_eq!(display_title("Micro Mages").1, None);
    }

    #[test]
    fn underscore_from_download() {
        let g = make_game("0".into(), "Legend of Zelda, The_ A Link to the Past", Console::Snes, Path::new("x.zip"), None, 0);
        assert_eq!(g.name, "Legend of Zelda, The - A Link to the Past");
        assert_eq!(g.title, "The Legend of Zelda: A Link to the Past");
    }

    #[test]
    fn thumb_names() {
        assert_eq!(thumbnail_name("Tom & Jerry: x"), "Tom _ Jerry_ x");
    }

    #[test]
    fn zip_roundtrip() {
        let dir = std::env::temp_dir().join(format!("arkan-lib-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let rom: Vec<u8> = (0..32768u32).map(|i| (i % 251) as u8).collect();
        let zp = dir.join("Test Game (USA).zip");
        {
            let mut w = zip::ZipWriter::new(File::create(&zp).unwrap());
            w.start_file("Test Game (USA).sfc", zip::write::SimpleFileOptions::default()).unwrap();
            std::io::Write::write_all(&mut w, &rom).unwrap();
            w.finish().unwrap();
        }
        let games = scan(&[dir.clone()]);
        assert_eq!(games.len(), 1);
        assert_eq!(games[0].id, format!("{:08x}", crc32fast::hash(&rom)));
        assert_eq!(games[0].title, "Test Game");
        let out = materialize(&zp, &dir.join("cache")).unwrap();
        assert_eq!(std::fs::read(out).unwrap(), rom);
        std::fs::remove_dir_all(&dir).unwrap();
    }
    #[test]
    fn goodtools_names() {
        assert_eq!(good_to_no_intro("Legend of Zelda, The - Ocarina of Time (U) (V1.2) [!]"), "Legend of Zelda, The - Ocarina of Time (USA) (Rev 2)");
        assert_eq!(good_to_no_intro("Super Mario 64 (U) [!]"), "Super Mario 64 (USA)");
        assert_eq!(good_to_no_intro("Mario Kart 64 (E) (V1.0) [!]"), "Mario Kart 64 (Europe)");
        assert_eq!(good_to_no_intro("Metroid Fusion (USA)"), "Metroid Fusion (USA)");
        assert_eq!(good_to_no_intro("Tetris"), "Tetris");
    }

    #[test]
    fn n64_byte_orders() {
        let z64: Vec<u8> = (0u8..16).map(|i| [0x80, 0x37, 0x12, 0x40][i as usize % 4] ^ (i & 0xf0)).collect();
        let mut v64: Vec<u8> = z64.chunks(2).flat_map(|c| [c[1], c[0]]).collect();
        let mut n64: Vec<u8> = z64.chunks(4).flat_map(|c| [c[3], c[2], c[1], c[0]]).collect();
        let mut plain = z64.clone();
        let want = content_crc(Console::N64, &mut plain);
        assert_eq!(content_crc(Console::N64, &mut v64), want);
        assert_eq!(content_crc(Console::N64, &mut n64), want);
        assert_eq!(Console::from_ext("z64"), Some(Console::N64));
        assert_eq!(Console::from_ext("gba"), Some(Console::Gba));
    }

    #[test]
    fn ps1_zip_cue_bin() {
        let dir = std::env::temp_dir().join(format!("arkan-lib-ps1-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let bin: Vec<u8> = (0..2352 * 20u32).map(|i| (i % 253) as u8).collect();
        let cue = b"FILE \"Disco (USA) (Disc 1).bin\" BINARY\n  TRACK 01 MODE2/2352\n    INDEX 01 00:00:00\n";
        let zp = dir.join("Disco (USA) (Disc 1).zip");
        {
            let mut w = zip::ZipWriter::new(File::create(&zp).unwrap());
            let o = zip::write::SimpleFileOptions::default();
            w.start_file("Disco (USA) (Disc 1).bin", o).unwrap();
            std::io::Write::write_all(&mut w, &bin).unwrap();
            w.start_file("Disco (USA) (Disc 1).cue", o).unwrap();
            std::io::Write::write_all(&mut w, cue).unwrap();
            w.finish().unwrap();
        }
        let games = scan(&[dir.clone()]);
        assert_eq!(games.len(), 1);
        let g = &games[0];
        assert_eq!(g.console, Console::Ps1);
        assert_eq!(g.id, format!("{:08x}", crc32fast::hash(&bin)));
        assert_eq!(g.title, "Disco");
        let out = materialize(&zp, &dir.join("cache")).unwrap();
        assert!(out.ends_with("Disco (USA) (Disc 1).cue"));
        assert_eq!(std::fs::read(out.with_extension("bin")).unwrap(), bin);
        // segunda vez reaproveita o que já foi extraído
        assert_eq!(materialize(&zp, &dir.join("cache")).unwrap(), out);
        std::fs::remove_dir_all(&dir).unwrap();
    }
}

// ---------------------------------------------------------------------------
// Preferências de vídeo (compartilhadas entre o hub e o runtime)
// ---------------------------------------------------------------------------

/// Preferências de vídeo, gravadas em `<dados>/video.json`. O hub edita na tela
/// de ajustes; o runtime lê ao abrir o jogo e grava o que mudar no menu do jogo.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, serde::Deserialize)]
#[serde(default)]
pub struct Video {
    pub scanlines: bool,
    pub fullscreen: bool,
    /// Tamanho inicial da janela, em múltiplos da resolução do console.
    pub scale: u32,
}

impl Default for Video {
    fn default() -> Self {
        Self { scanlines: false, fullscreen: false, scale: 3 }
    }
}

impl Video {
    pub fn path(data: &Path) -> PathBuf {
        data.join("video.json")
    }

    pub fn load(data: &Path) -> Self {
        std::fs::read(Self::path(data))
            .ok()
            .and_then(|b| serde_json::from_slice::<Video>(&b).ok())
            .map(|mut v| {
                v.scale = v.scale.clamp(1, 8);
                v
            })
            .unwrap_or_default()
    }

    pub fn save(&self, data: &Path) -> io::Result<()> {
        std::fs::create_dir_all(data)?;
        std::fs::write(Self::path(data), serde_json::to_vec_pretty(self).expect("serializa"))
    }
}

/// Extrai todos os arquivos do .zip (disco de PS1: .cue + faixas) para
/// `<cache>/<nome do zip>/` e devolve o caminho do arquivo principal (`main`).
/// Arquivos já extraídos com o mesmo tamanho são reaproveitados.
fn extract_all(z: &mut zip::ZipArchive<File>, path: &Path, cache_dir: &Path, main: &str) -> Result<PathBuf> {
    let stem = path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_else(|| "disco".into());
    let dir = cache_dir.join(stem);
    std::fs::create_dir_all(&dir)?;
    for i in 0..z.len() {
        let mut f = z.by_index(i)?;
        if f.is_dir() {
            continue;
        }
        // achata as pastas internas: o .cue referencia as faixas pelo nome
        let Some(base) = Path::new(f.name()).file_name().map(|s| s.to_owned()) else { continue };
        let out = dir.join(&base);
        if out.metadata().map(|m| m.len() == f.size()).unwrap_or(false) {
            continue;
        }
        let tmp = dir.join(format!(".{}.part", base.to_string_lossy()));
        io::copy(&mut f, &mut File::create(&tmp)?)?;
        std::fs::rename(&tmp, &out)?;
    }
    Ok(dir.join(main))
}
