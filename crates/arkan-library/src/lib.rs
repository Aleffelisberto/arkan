//! Biblioteca de jogos do Arkan.
//!
//! - [`scan`] percorre as pastas do usuário e devolve os jogos encontrados,
//!   inclusive os que estão dentro de `.zip`;
//! - cada jogo é identificado pelo CRC32 do conteúdo (o mesmo das DATs
//!   No-Intro), não pelo nome do arquivo;
//! - [`materialize`] extrai o jogo de um `.zip` para a pasta de cache quando o
//!   core precisa de um arquivo de verdade no disco.

pub mod battery;
pub mod compat;
mod disc;
mod sevenz;
pub mod controls;
pub mod game_settings;
pub use game_settings::GameSettings;

use serde::{Deserialize, Serialize};
use std::fs::File;
use std::collections::HashSet;
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("{0}")]
    Io(#[from] io::Error),
    #[error("zip inválido: {0}")]
    Zip(#[from] zip::result::ZipError),
    #[error("7z inválido: {0}")]
    SevenZip(String),
    #[error("nenhum jogo compatível dentro de {0}")]
    EmptyArchive(PathBuf),
}

pub type Result<T> = std::result::Result<T, Error>;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Console {
    #[serde(rename = "SNES")]
    Snes,
    #[serde(rename = "PS1")]
    Ps1,
    #[serde(rename = "N64")]
    N64,
    #[serde(rename = "GBA")]
    Gba,
    #[serde(rename = "PS2")]
    Ps2,
}

impl Console {
    /// Console de um arquivo pela extensão (sem o ponto, minúscula).
    pub fn from_ext(ext: &str) -> Option<Self> {
        match ext {
            "sfc" | "smc" => Some(Self::Snes),
            "cue" | "chd" | "pbp" => Some(Self::Ps1),
            "z64" | "n64" | "v64" => Some(Self::N64),
            "gba" => Some(Self::Gba),
            // .cue e .chd também servem ao PS2: `identify` olha o disco para decidir
            "iso" | "cso" | "zso" => Some(Self::Ps2),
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
            Self::Ps2 => "Sony - PlayStation 2",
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
        Some([0x37, 0x80, 0x40, 0x12]) => buf.as_chunks_mut::<2>().0.iter_mut().for_each(|c| c.swap(0, 1)),
        // .n64: palavras de 32 bits invertidas
        Some([0x40, 0x12, 0x37, 0x80]) => buf.as_chunks_mut::<4>().0.iter_mut().for_each(|c| c.reverse()),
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
    // Antes de ordenar: a mesma ROM em duas pastas com nomes diferentes não fica vizinha
    // depois da ordenação por título, e id repetido quebra a lista do hub (chave do Svelte).
    let mut seen = HashSet::new();
    out.retain(|g| seen.insert(g.id.clone()));
    out.sort_by_key(|g| g.title.to_lowercase());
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
        // segue links; FIFO, socket e dispositivo ficam de fora (abrir um FIFO trava)
        let Ok(meta) = std::fs::metadata(&p) else { continue };
        if meta.is_dir() {
            if depth < 4 {
                walk(&p, depth + 1, out);
            }
            continue;
        }
        if !meta.is_file() {
            continue;
        }
        if let Ok(Some(g)) = identify(&p) {
            out.push(g);
        }
    }
}

/// Parece arquivo de jogo pela extensão (inclui .zip e .7z, que podem ter um dentro).
/// Só uma estimativa rápida para o navegador de pastas; quem decide é o `scan`.
pub fn looks_like_game(p: &Path) -> bool {
    let e = ext_of(p);
    Console::from_ext(&e).is_some() || e == "zip" || e == "7z"
}

fn ext_of(p: &Path) -> String {
    p.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default()
}

fn stem_of(name: &str) -> &str {
    name.rsplit_once('.').map(|(s, _)| s).unwrap_or(name)
}

fn base_name(inner: &str) -> String {
    Path::new(inner).file_name().map(|s| s.to_string_lossy().into_owned()).unwrap_or_else(|| inner.to_string())
}

/// Nome de arquivo seguro para extrair uma entrada do zip (sem pastas, sem "..").
fn safe_base(inner: &str) -> Option<String> {
    let name = Path::new(inner).file_name()?.to_string_lossy().into_owned();
    (!name.is_empty() && !name.starts_with('.')).then_some(name)
}

fn ext_of_name(name: &str) -> String {
    name.rsplit_once('.').map(|(_, e)| e.to_lowercase()).unwrap_or_default()
}

/// Maior ROM de cartucho aceita (SNES/N64/GBA). As maiores reais têm 64 MB; acima disso
/// não é ROM, e ler o tamanho declarado num zip malformado poderia esgotar a memória.
const MAX_ROM: u64 = 128 << 20;

/// Quanto de um disco dentro de .zip se lê procurando o SYSTEM.CNF (sem extrair o resto).
const DISC_PEEK: u64 = 64 << 20;

/// Lê até `MAX_ROM` bytes, sem reservar memória pelo tamanho que o arquivo diz ter.
fn read_rom(r: impl Read) -> io::Result<Vec<u8>> {
    let mut buf = Vec::new();
    r.take(MAX_ROM).read_to_end(&mut buf)?;
    Ok(buf)
}

/// PS1 ou PS2? O SYSTEM.CNF decide; sem ele vale a extensão.
fn apply_disc(console: Console, disc: Option<&disc::Disc>) -> Console {
    match disc {
        Some(d) if d.ps2 => Console::Ps2,
        Some(_) if console == Console::Ps2 => Console::Ps1,
        _ => console,
    }
}

/// Identifica um arquivo. `Ok(None)` quando não é jogo de um console suportado.
pub fn identify(path: &Path) -> Result<Option<Game>> {
    let ext = ext_of(path);
    if !std::fs::metadata(path)?.is_file() {
        return Ok(None);
    }
    if ext == "7z" {
        return sevenz::identify(path);
    }
    if ext == "zip" {
        let mut z = zip::ZipArchive::new(File::open(path)?)?;
        for i in 0..z.len() {
            let f = z.by_index_raw(i)?;
            let inner = f.name().to_string();
            let Some(console) = Console::from_ext(&ext_of_name(&inner)) else { continue };
            let size = f.size();
            drop(f);
            if matches!(console, Console::Ps1 | Console::Ps2) {
                return Ok(Some(disc_in_zip(&mut z, path, i, &inner, console)?));
            }
            if size > MAX_ROM {
                continue;
            }
            // Só lê o arquivo quando o CRC do zip não serve (cabeçalho do SNES, N64 fora de ordem).
            let id = if (console == Console::Snes && size % 1024 == 512) || console == Console::N64 {
                content_crc(console, &mut read_rom(z.by_index(i)?)?)
            } else {
                format!("{:08x}", z.by_index_raw(i)?.crc32())
            };
            return Ok(Some(make_game(id, stem_of(&base_name(&inner)), console, path, Some(inner), size)));
        }
        return Ok(None);
    }
    let Some(mut console) = Console::from_ext(&ext) else { return Ok(None) };
    // (o metadata de cima já garantiu arquivo comum: um FIFO aqui travaria a leitura)
    let size = std::fs::metadata(path)?.len();
    // Discos: o mesmo formato serve a PS1 e PS2. O SYSTEM.CNF diz qual é (BOOT2 = PS2)
    // e traz o código do jogo (ex.: SLUS_209.46), que vira o id.
    let disc = match ext.as_str() {
        "iso" => disc::read_iso(path),
        "cue" => disc::read_cue(path),
        "chd" => disc::read_chd(path),
        _ => None,
    };
    console = apply_disc(console, disc.as_ref());
    let id = match console {
        Console::Snes | Console::N64 | Console::Gba if size > MAX_ROM => return Ok(None),
        Console::Snes | Console::N64 | Console::Gba => content_crc(console, &mut read_rom(File::open(path)?)?),
        // Discos grandes: no PS2, o código do jogo (SLUS-20946); sem ele, e no PS1 (para não
        // mudar o id de quem já tem tempo de jogo salvo), o CRC do caminho.
        Console::Ps2 if disc.as_ref().is_some_and(|d| d.serial.is_some()) => disc.and_then(|d| d.serial).unwrap_or_default(),
        Console::Ps1 | Console::Ps2 => format!("p{:08x}", crc32fast::hash(path.to_string_lossy().as_bytes())),
    };
    let fname = path.file_name().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    Ok(Some(make_game(id, stem_of(&fname), console, path, None, size)))
}

/// Código do disco (ex.: "SLUS-20743") de uma imagem .iso, .cue ou .chd já no disco.
pub fn disc_serial(path: &Path) -> Option<String> {
    let ext = path.extension()?.to_string_lossy().to_lowercase();
    let disc = match ext.as_str() {
        "iso" => disc::read_iso(path),
        "cue" => disc::read_cue(path),
        "chd" => disc::read_chd(path),
        _ => None,
    };
    disc.and_then(|d| d.serial)
}

/// Disco de PlayStation dentro de um .zip (.cue + .bin, .iso, .chd). O mesmo formato serve
/// a PS1 e PS2, então espia o SYSTEM.CNF lendo só o começo da entrada (sem extrair).
/// PS1: o id é o CRC32 da maior faixa, que o zip já guarda no cabeçalho e é o mesmo das
/// DATs do Redump. PS2: o código do jogo, como nos discos soltos; sem ele, o mesmo CRC.
fn disc_in_zip(z: &mut zip::ZipArchive<File>, path: &Path, idx: usize, entry: &str, console: Console) -> Result<Game> {
    let (mut total, mut best) = (0u64, (0u64, 0u32));
    for i in 0..z.len() {
        let f = z.by_index_raw(i)?;
        total = total.saturating_add(f.size());
        if f.size() > best.0 {
            best = (f.size(), f.crc32());
        }
    }
    let disc = peek_disc_in_zip(z, idx, entry);
    let console = apply_disc(console, disc.as_ref());
    let id = match disc.and_then(|d| d.serial) {
        Some(serial) if console == Console::Ps2 => serial,
        _ => format!("{:08x}", best.1),
    };
    Ok(make_game(id, stem_of(&base_name(entry)), console, path, Some(entry.to_string()), total))
}

/// SYSTEM.CNF de um disco dentro do zip, lendo no máximo `DISC_PEEK` bytes da entrada.
/// Qualquer erro vira `None` (fica a extensão): um zip estranho não some da biblioteca.
fn peek_disc_in_zip(z: &mut zip::ZipArchive<File>, idx: usize, entry: &str) -> Option<disc::Disc> {
    match ext_of_name(entry).as_str() {
        "iso" => disc::from_image(disc::Prefix::new(z.by_index(idx).ok()?, DISC_PEEK)),
        "chd" => disc::chd_from(disc::Prefix::new(z.by_index(idx).ok()?, DISC_PEEK)),
        "cue" => {
            let mut text = String::new();
            z.by_index(idx).ok()?.take(64 * 1024).read_to_string(&mut text).ok()?;
            let want = base_name(disc::cue_file(&text)?);
            // o materialize achata as pastas do zip, então a faixa é achada pelo nome do arquivo
            let j = (0..z.len()).find(|&j| z.by_index_raw(j).is_ok_and(|f| !f.is_dir() && base_name(f.name()) == want))?;
            disc::from_image(disc::Prefix::new(z.by_index(j).ok()?, DISC_PEEK))
        }
        _ => None,
    }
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
///
/// A pasta no cache leva o CRC32 do conteúdo: dois zips com um arquivo de mesmo nome e
/// tamanho (uma tradução ao lado do original) não podem abrir um o jogo do outro.
pub fn materialize(path: &Path, cache_dir: &Path) -> Result<PathBuf> {
    if ext_of(path) == "7z" {
        return sevenz::materialize(path, cache_dir);
    }
    if ext_of(path) != "zip" {
        return Ok(path.to_path_buf());
    }
    let mut z = zip::ZipArchive::new(File::open(path)?)?;
    for i in 0..z.len() {
        let f = z.by_index_raw(i)?;
        let Some(base) = safe_base(f.name()) else { continue };
        let (size, crc) = (f.size(), f.crc32());
        drop(f);
        match Console::from_ext(&ext_of_name(&base)) {
            // mesmo critério do `identify`, para os dois escolherem a mesma entrada
            Some(Console::Snes | Console::N64 | Console::Gba) if size > MAX_ROM => continue,
            Some(Console::Snes | Console::N64 | Console::Gba | Console::Ps2) => {}
            // .cue/.chd: disco de várias faixas, extrai tudo junto
            Some(Console::Ps1) => return extract_all(&mut z, cache_dir, &base),
            None => continue,
        }
        let dir = cache_dir.join(format!("{crc:08x}"));
        let out = dir.join(&base);
        if out.metadata().is_ok_and(|m| m.is_file() && m.len() == size) {
            return Ok(out);
        }
        std::fs::create_dir_all(&dir)?;
        extract_to(&mut z.by_index(i)?, &dir, &base)?;
        return Ok(out);
    }
    Err(Error::EmptyArchive(path.to_path_buf()))
}

/// Extrai para `dir/base` via um temporário com nome próprio (`.<base>.<pid>.part`):
/// `with_extension("part")` faria Jogo.sfc e Jogo.gba disputarem o mesmo temporário.
fn extract_to(f: &mut impl Read, dir: &Path, base: &str) -> io::Result<()> {
    let tmp = dir.join(format!(".{base}.{}.part", std::process::id()));
    let res = (|| {
        let mut out = File::create(&tmp)?;
        io::copy(f, &mut out)?;
        out.sync_all()?;
        std::fs::rename(&tmp, dir.join(base))
    })();
    if res.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    res
}

/// Grava `bytes` em `path` sem deixar o arquivo pela metade se o programa cair no meio:
/// escreve num temporário na mesma pasta e troca com `rename` (atômico no mesmo disco).
pub fn write_atomic(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let dir = path.parent().filter(|d| !d.as_os_str().is_empty()).unwrap_or(Path::new("."));
    std::fs::create_dir_all(dir)?;
    let name = path.file_name().ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "caminho sem nome de arquivo"))?;
    // pid + contador: dois processos (hub e runtime) ou duas threads não dividem o temporário
    static SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let n = SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let tmp = dir.join(format!(".{}.{}.{n}.tmp", name.to_string_lossy(), std::process::id()));
    let res = (|| {
        let mut f = File::create(&tmp)?;
        f.write_all(bytes)?;
        f.flush()?;
        f.sync_all()?;
        std::fs::rename(&tmp, path)
    })();
    if res.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    res
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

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
        let games = scan(std::slice::from_ref(&dir));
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
        assert_eq!(Console::from_ext("iso"), Some(Console::Ps2));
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
        let games = scan(std::slice::from_ref(&dir));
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

    fn test_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("arkan-lib-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn write_zip(path: &Path, files: &[(&str, &[u8])]) {
        let mut w = zip::ZipWriter::new(File::create(path).unwrap());
        for (name, data) in files {
            w.start_file(*name, zip::write::SimpleFileOptions::default()).unwrap();
            w.write_all(data).unwrap();
        }
        w.finish().unwrap();
    }

    #[test]
    fn dedup_non_adjacent() {
        let dir = test_dir("dedup");
        let rom: Vec<u8> = (0..4096u32).map(|i| (i % 249) as u8).collect();
        std::fs::create_dir_all(dir.join("a")).unwrap();
        std::fs::create_dir_all(dir.join("b")).unwrap();
        // mesmo conteúdo, nomes que ficam longe na ordem por título, com outro jogo no meio
        std::fs::write(dir.join("a/Aaa.sfc"), &rom).unwrap();
        std::fs::write(dir.join("a/Mmm.sfc"), vec![7u8; 4096]).unwrap();
        std::fs::write(dir.join("b/Zzz.sfc"), &rom).unwrap();
        let games = scan(&[dir.join("a"), dir.join("b")]);
        assert_eq!(games.len(), 2);
        let ids: HashSet<_> = games.iter().map(|g| &g.id).collect();
        assert_eq!(ids.len(), 2);
        // fica o primeiro encontrado
        assert!(games.iter().any(|g| g.title == "Aaa"));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn materialize_same_name_different_zips() {
        let dir = test_dir("collide");
        let orig = vec![1u8; 8192];
        let hack = vec![2u8; 8192];
        std::fs::create_dir_all(dir.join("x")).unwrap();
        std::fs::create_dir_all(dir.join("y")).unwrap();
        let (za, zb) = (dir.join("x/Jogo.zip"), dir.join("y/Jogo (Traducao).zip"));
        write_zip(&za, &[("Jogo.sfc", &orig)]);
        write_zip(&zb, &[("Jogo.sfc", &hack)]);
        let cache = dir.join("cache");
        let a = materialize(&za, &cache).unwrap();
        let b = materialize(&zb, &cache).unwrap();
        assert_ne!(a, b);
        assert_eq!(std::fs::read(&a).unwrap(), orig);
        assert_eq!(std::fs::read(&b).unwrap(), hack);
        // e de novo, já no cache, cada um continua com o seu
        assert_eq!(std::fs::read(materialize(&za, &cache).unwrap()).unwrap(), orig);

        // discos com o mesmo nome em pastas diferentes também
        let cue = b"FILE \"D.bin\" BINARY\n";
        let (da, db) = (dir.join("x/D.zip"), dir.join("y/D.zip"));
        write_zip(&da, &[("D.cue", cue), ("D.bin", &orig)]);
        write_zip(&db, &[("D.cue", cue), ("D.bin", &hack)]);
        let a = materialize(&da, &cache).unwrap();
        let b = materialize(&db, &cache).unwrap();
        assert_ne!(a, b);
        assert_eq!(std::fs::read(a.with_extension("bin")).unwrap(), orig);
        assert_eq!(std::fs::read(b.with_extension("bin")).unwrap(), hack);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn ps2_iso_in_zip() {
        let dir = test_dir("ps2zip");
        let iso = disc::tests::iso("BOOT2 = cdrom0:\\SLUS_209.46;1\n", 2048, 0);
        let zp = dir.join("God of War (USA).zip");
        write_zip(&zp, &[("God of War (USA).iso", &iso)]);
        let g = identify(&zp).unwrap().unwrap();
        assert_eq!(g.console, Console::Ps2);
        assert_eq!(g.id, "SLUS-20946");

        // .cue/.bin de PS2 no zip não é mais confundido com PS1
        let bin = disc::tests::iso("BOOT2 = cdrom0:\\SLES_123.45;1\n", 2352, 24);
        let zp = dir.join("Outro (Europe).zip");
        write_zip(&zp, &[("Outro (Europe).cue", b"FILE \"Outro (Europe).bin\" BINARY\n"), ("Outro (Europe).bin", &bin)]);
        let g = identify(&zp).unwrap().unwrap();
        assert_eq!((g.console, g.id.as_str()), (Console::Ps2, "SLES-12345"));

        // e um .iso de PS1 no zip vira PS1, com o CRC da maior entrada
        let iso1 = disc::tests::iso("BOOT = cdrom:\\SCUS_944.26;1\n", 2048, 0);
        let zp = dir.join("Velho (USA).zip");
        write_zip(&zp, &[("Velho (USA).iso", &iso1)]);
        let g = identify(&zp).unwrap().unwrap();
        assert_eq!((g.console, g.id), (Console::Ps1, format!("{:08x}", crc32fast::hash(&iso1))));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn ps2_iso_in_7z() {
        let dir = test_dir("ps2-7z");
        let src = dir.join("src");
        std::fs::create_dir_all(&src).unwrap();
        let iso = disc::tests::iso("BOOT2 = cdrom0:\\SLUS_207.43;1\n", 2048, 0);
        std::fs::write(src.join("Prince of Persia (USA).iso"), &iso).unwrap();
        std::fs::write(src.join("readme.html"), b"<p>oi</p>").unwrap();
        let sz = dir.join("Prince of Persia (USA).7z");
        sevenz_rust2::compress_to_path(&src, &sz).unwrap();
        let g = identify(&sz).unwrap().unwrap();
        assert_eq!((g.console, g.id.as_str()), (Console::Ps2, "SLUS-20743"));
        assert_eq!(g.inner.as_deref(), Some("Prince of Persia (USA).iso"));
        // extrai uma vez para o cache e devolve o .iso; na segunda reaproveita
        let cache = dir.join("cache");
        let out = materialize(&sz, &cache).unwrap();
        assert_eq!(std::fs::read(&out).unwrap(), iso);
        assert_eq!(materialize(&sz, &cache).unwrap(), out);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn scan_skips_fifo() {
        let dir = test_dir("fifo");
        // um FIFO com nome de jogo travaria a busca para sempre no open/read
        let ok = std::process::Command::new("mkfifo").arg(dir.join("Preso.iso")).status().is_ok_and(|s| s.success());
        if ok {
            std::fs::write(dir.join("faixa.bin"), b"x").unwrap();
            std::process::Command::new("mkfifo").arg(dir.join("faixa2.bin")).status().unwrap();
            std::fs::write(dir.join("Preso2.cue"), "FILE \"faixa2.bin\" BINARY\n").unwrap();
            let games = scan(std::slice::from_ref(&dir));
            assert_eq!(games.len(), 1); // só o .cue, sem disco legível (fica PS1)
            assert_eq!(identify(&dir.join("Preso.iso")).unwrap().map(|g| g.id), None);
        }
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn write_atomic_replaces() {
        let dir = test_dir("atomic");
        let p = dir.join("sub/video.json");
        write_atomic(&p, b"um").unwrap();
        write_atomic(&p, b"dois").unwrap();
        assert_eq!(std::fs::read(&p).unwrap(), b"dois");
        // não sobra temporário na pasta
        assert_eq!(std::fs::read_dir(dir.join("sub")).unwrap().count(), 1);

        let v = Video { ps2_resolution: 3, ..Video::default() };
        v.save(&dir).unwrap();
        assert_eq!(Video::load(&dir).ps2_resolution, 2);
        let mut v = Video::default();
        assert!(v.set_resolution(Console::Ps1, 9));
        assert_eq!(v.resolution(Console::Ps1), 5);
        assert!(!v.set_resolution(Console::Snes, 2));
        assert!(v.set_filter(Console::Snes, Filter2d::Crt));
        assert!(!v.set_filter(Console::Gba, Filter2d::Crt));
        assert!(!v.set_filter(Console::Ps1, Filter2d::Pixel));
        assert_eq!(v.filter(Console::Snes), Some(Filter2d::Crt));
        assert_eq!(v.filter(Console::Ps2), None);
        v.save(&dir).unwrap();
        assert_eq!(Video::load(&dir).snes_filter, Filter2d::Crt);
        // filtro que não serve no console vale como o padrão
        std::fs::write(Video::path(&dir), br#"{"gba_filter": "crt", "scale": 4}"#).unwrap();
        assert_eq!(Video::load(&dir).filter(Console::Gba), Some(Filter2d::Smooth));
        std::fs::write(Video::path(&dir), br#"{"postfx": "aa"}"#).unwrap();
        let v = Video::load(&dir);
        assert_eq!((v.postfx, v.postfx.next(), v.ps2_enhanced, v.ps2_bios_intro), (PostFx::Aa, PostFx::Off, true, false));
        std::fs::write(Video::path(&dir), br#"{"ps2_bios_intro": true}"#).unwrap();
        assert!(Video::load(&dir).ps2_bios_intro);
        std::fs::write(Video::path(&dir), br#"{"scale": 2}"#).unwrap();
        assert_eq!(Video::load(&dir), Video { scale: 2, ..Video::default() });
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
    /// Resolução interna do PS2, em múltiplos da nativa: 1, 2, 4 ou 8.
    pub ps2_resolution: u32,
    /// Resolução interna do PS1 (1 a 5×). Acima de 1×, o PS1 desenha pela GPU (Vulkan) com
    /// correção de geometria (PGXP); em 1×, pelo renderizador por software, o mais fiel.
    pub ps1_resolution: u32,
    /// Resolução interna do N64 (1, 2 ou 4×). Acima de 1×, o RDP desenha pela GPU
    /// (paraLLEl-RDP, Vulkan); em 1×, pelo Angrylion, por software.
    pub n64_resolution: u32,
    /// Consoles 3D (PS1, N64, PS2): redimensiona com bicúbico nítido em vez de repetir o
    /// pixel. Os 2D (SNES, GBA) ficam sempre com o pixel cru.
    pub sharp_3d: bool,
    /// Filtro do SNES: pixel cru, suave ou TV de tubo.
    pub snes_filter: Filter2d,
    /// Filtro do GBA: pixel cru, suave ou tela LCD.
    pub gba_filter: Filter2d,
    /// GBA: cores como na tela do aparelho (menos saturadas e mais escuras que as do jogo
    /// cru, que foram pensadas para ela). Opção do mGBA.
    pub gba_color: bool,
    /// Pós-processamento dos consoles 3D (PS1, N64, PS2), feito pelo Arkan antes de esticar.
    pub postfx: PostFx,
    /// PS2: filtro anisotrópico 16× e blending de precisão alta (opções do core).
    pub ps2_enhanced: bool,
    /// PS2: mostra a abertura da BIOS ao ligar (o core pula por padrão, com o Fast Boot).
    pub ps2_bios_intro: bool,
    /// Vibração do controle, quando o jogo pede (PS1, PS2 e o Rumble Pak do N64).
    pub rumble: bool,
    /// PS2: widescreen 16:9 nos jogos que têm o patch, se o jogo não tiver o seu ajuste.
    pub widescreen: bool,
    /// O app do Arkan abre em tela cheia ("modo console").
    pub hub_fullscreen: bool,
    /// Minutos parado no hub até a proteção de tela (0: nunca).
    pub screensaver_min: u32,
    /// Abertura curta (logo e som) ao abrir o Arkan.
    pub boot_intro: bool,
    /// Volume dos jogos, de 0 a 100, separado do volume do computador: dá para jogar baixinho
    /// com música tocando em outro programa.
    pub game_volume: u8,
}

impl Default for Video {
    fn default() -> Self {
        Self {
            scanlines: false,
            fullscreen: false,
            scale: 3,
            ps2_resolution: 1,
            ps1_resolution: 1,
            n64_resolution: 1,
            sharp_3d: true,
            snes_filter: Filter2d::Smooth,
            gba_filter: Filter2d::Smooth,
            gba_color: true,
            postfx: PostFx::AaColor,
            ps2_enhanced: true,
            ps2_bios_intro: false,
            rumble: true,
            widescreen: false,
            hub_fullscreen: true,
            screensaver_min: 5,
            boot_intro: true,
            game_volume: 100,
        }
    }
}

/// Pós-processamento dos consoles 3D, na resolução do jogo (antes de esticar até a tela).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PostFx {
    Off,
    /// FXAA: suaviza o serrilhado das bordas.
    Aa,
    /// FXAA e realce de cor (vibrance: satura mais as cores apagadas que as fortes).
    #[default]
    AaColor,
}

impl PostFx {
    pub const ALL: [PostFx; 3] = [PostFx::AaColor, PostFx::Aa, PostFx::Off];

    pub fn label(self) -> &'static str {
        match self {
            PostFx::Off => "desligado",
            PostFx::Aa => "sem serrilhado",
            PostFx::AaColor => "sem serrilhado + cores vivas",
        }
    }

    pub fn next(self) -> PostFx {
        let i = Self::ALL.iter().position(|p| *p == self).unwrap_or(0);
        Self::ALL[(i + 1) % Self::ALL.len()]
    }
}

/// Como os consoles 2D (SNES, GBA) chegam à tela.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Filter2d {
    /// O pixel mais próximo: em escalas quebradas, uns pixels saem maiores que outros.
    Pixel,
    /// Pixels nítidos e todos do mesmo tamanho: só a borda entre dois pixels é suavizada.
    #[default]
    Smooth,
    /// TV de tubo: linhas de varredura que engrossam no claro e máscara de fósforo.
    Crt,
    /// Tela LCD de portátil: a grade fina entre os pixels.
    Lcd,
}

impl Filter2d {
    /// Filtros que fazem sentido no console, na ordem do menu.
    pub fn choices(c: Console) -> &'static [Filter2d] {
        match c {
            Console::Snes => &[Filter2d::Smooth, Filter2d::Crt, Filter2d::Pixel],
            Console::Gba => &[Filter2d::Smooth, Filter2d::Lcd, Filter2d::Pixel],
            _ => &[],
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Filter2d::Pixel => "pixel cru",
            Filter2d::Smooth => "suave",
            Filter2d::Crt => "TV de tubo",
            Filter2d::Lcd => "tela LCD",
        }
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
                // só potências de 2 (o que o core aceita); arredonda para baixo, que pesa menos
                v.ps2_resolution = game_settings::normalize_resolution(Console::Ps2, v.ps2_resolution);
                v.ps1_resolution = game_settings::normalize_resolution(Console::Ps1, v.ps1_resolution);
                v.n64_resolution = game_settings::normalize_resolution(Console::N64, v.n64_resolution);
                v
            })
            .unwrap_or_default()
    }

    /// Resolução interna geral do console (1 nos que não têm o ajuste).
    pub fn resolution(&self, c: Console) -> u32 {
        match c {
            Console::Ps2 => self.ps2_resolution,
            Console::Ps1 => self.ps1_resolution,
            Console::N64 => self.n64_resolution,
            _ => 1,
        }
    }

    /// Troca a resolução geral do console, já no passo válido; false se ele não tem o ajuste.
    pub fn set_resolution(&mut self, c: Console, r: u32) -> bool {
        let r = game_settings::normalize_resolution(c, r);
        match c {
            Console::Ps2 => self.ps2_resolution = r,
            Console::Ps1 => self.ps1_resolution = r,
            Console::N64 => self.n64_resolution = r,
            _ => return false,
        }
        true
    }

    /// Filtro 2D em uso no console (`None` nos que não têm o ajuste).
    pub fn filter(&self, c: Console) -> Option<Filter2d> {
        let f = match c {
            Console::Snes => self.snes_filter,
            Console::Gba => self.gba_filter,
            _ => return None,
        };
        // um filtro de outro console (CRT no GBA) vale como o padrão
        Some(if Filter2d::choices(c).contains(&f) { f } else { Filter2d::default() })
    }

    /// Troca o filtro do console; false se ele não tem o ajuste ou o filtro não serve nele.
    pub fn set_filter(&mut self, c: Console, f: Filter2d) -> bool {
        if !Filter2d::choices(c).contains(&f) {
            return false;
        }
        match c {
            Console::Snes => self.snes_filter = f,
            Console::Gba => self.gba_filter = f,
            _ => return false,
        }
        true
    }

    pub fn save(&self, data: &Path) -> io::Result<()> {
        // atômico: hub e runtime gravam este arquivo, e um meio-escrito voltaria ao padrão
        write_atomic(&Self::path(data), &serde_json::to_vec_pretty(self).expect("serializa"))
    }
}

/// Extrai todos os arquivos do .zip (disco: .cue + faixas) para `<cache>/<chave>/` e
/// devolve o caminho do arquivo principal (`main`). A chave é o CRC32 dos nomes e CRCs de
/// todas as entradas: só o mesmo conjunto de arquivos cai na mesma pasta, então dentro
/// dela basta o tamanho para reaproveitar o que já foi extraído.
fn extract_all(z: &mut zip::ZipArchive<File>, cache_dir: &Path, main: &str) -> Result<PathBuf> {
    let mut key = crc32fast::Hasher::new();
    for i in 0..z.len() {
        let f = z.by_index_raw(i)?;
        key.update(f.name().as_bytes());
        key.update(&f.crc32().to_le_bytes());
        key.update(&f.size().to_le_bytes());
    }
    let dir = cache_dir.join(format!("{:08x}", key.finalize()));
    std::fs::create_dir_all(&dir)?;
    for i in 0..z.len() {
        let mut f = z.by_index(i)?;
        if f.is_dir() {
            continue;
        }
        // achata as pastas internas: o .cue referencia as faixas pelo nome
        let Some(base) = safe_base(f.name()) else { continue };
        let out = dir.join(&base);
        if out.metadata().is_ok_and(|m| m.is_file() && m.len() == f.size()) {
            continue;
        }
        extract_to(&mut f, &dir, &base)?;
    }
    Ok(dir.join(main))
}
