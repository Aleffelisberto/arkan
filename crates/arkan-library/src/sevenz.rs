//! Jogos dentro de `.7z`: o mesmo que o `.zip` faz, com o formato do 7-Zip.
//!
//! Diferença que importa: o 7z costuma ser "sólido" (um fluxo LZMA só para vários arquivos),
//! então ler uma entrada obriga a descompactar as que vêm antes dela no mesmo bloco. Para
//! identificar um disco o Arkan descompacta só o começo da entrada (o SYSTEM.CNF fica nos
//! primeiros megabytes) e para; o jogo inteiro só é extraído ao abrir, uma vez, para o cache.

use crate::{base_name, disc, ext_of_name, extract_to, make_game, safe_base, sniff, stem_of, Console, Error, Game, Result, DISC_PEEK, MAX_ROM};
use sevenz_rust2::{ArchiveReader, EntryDecision, Password};
use std::io::Read;
use std::path::{Path, PathBuf};

fn open(path: &Path) -> Result<ArchiveReader<std::fs::File>> {
    ArchiveReader::open(path, Password::empty()).map_err(|e| Error::SevenZip(e.to_string()))
}

/// Entradas com conteúdo (nome, tamanho, CRC32), na ordem do arquivo.
fn entries(r: &ArchiveReader<std::fs::File>) -> Vec<(String, u64, u32)> {
    r.archive()
        .files
        .iter()
        .filter(|f| f.has_stream && !f.is_directory)
        .map(|f| (f.name.clone(), f.size, if f.has_crc { f.crc as u32 } else { 0 }))
        .collect()
}

/// Nomes das entradas, para explicar por que um 7z ficou de fora.
pub(crate) fn names(path: &Path) -> Vec<String> {
    open(path).map(|r| entries(&r).into_iter().map(|(n, _, _)| n).collect()).unwrap_or_default()
}

/// A entrada que é o jogo: a primeira de um console suportado (mesmo critério do zip).
fn pick(list: &[(String, u64, u32)]) -> Option<(usize, Console)> {
    list.iter().enumerate().find_map(|(i, (name, size, _))| {
        let console = Console::from_ext(&ext_of_name(name))?;
        let cart = matches!(console, Console::Snes | Console::N64 | Console::Gba);
        (!cart || *size <= MAX_ROM).then_some((i, console))
    })
}

/// Sem extensão de jogo: a maior entrada de extensão genérica (`.bin`, `.img`...).
fn largest_ambiguous(list: &[(String, u64, u32)]) -> Option<usize> {
    list.iter()
        .enumerate()
        .filter(|(_, (n, size, _))| *size > 0 && sniff::AMBIGUOUS.contains(&ext_of_name(n).as_str()))
        .max_by_key(|(_, (_, size, _))| *size)
        .map(|(i, _)| i)
}

/// Chama `f` com o leitor da entrada `name` e para de descompactar logo depois.
fn with_entry<T>(path: &Path, name: &str, mut f: impl FnMut(&mut dyn Read) -> Option<T>) -> Option<T> {
    let mut r = open(path).ok()?;
    // Com várias threads o LZMA2 descompacta muito à frente antes de entregar o começo (15 s
    // num disco de PS2); com uma, o começo sai em ~0,1 s.
    r.set_thread_count(1);
    let mut out = None;
    r.for_each_entries_with_decision(|e, rd| {
        if e.name == name {
            out = f(rd);
            Ok(EntryDecision::Stop)
        } else {
            Ok(EntryDecision::Continue)
        }
    })
    .ok()?;
    out
}

/// O que é o disco dentro do 7z, descompactando no máximo `DISC_PEEK` bytes dele.
fn peek_disc(path: &Path, list: &[(String, u64, u32)], entry: &str) -> disc::Kind {
    let image = |name: &str| with_entry(path, name, |rd| Some(disc::kind(disc::Prefix::new(rd, DISC_PEEK)))).unwrap_or(disc::Kind::Unknown);
    match ext_of_name(entry).as_str() {
        // .cso e .pbp: o `kind` reconhece pelo cabeçalho
        "iso" | "cso" | "pbp" | "bin" | "img" | "mdf" | "rom" => image(entry),
        "chd" => with_entry(path, entry, |rd| Some(disc::chd_kind(disc::Prefix::new(rd, DISC_PEEK), path))).unwrap_or(disc::Kind::Unknown),
        "cue" => {
            let Some(text) = with_entry(path, entry, |rd| {
                let mut s = String::new();
                rd.take(64 * 1024).read_to_string(&mut s).ok().map(|_| s)
            }) else {
                return disc::Kind::Unknown;
            };
            let Some(want) = disc::cue_file(&text).map(base_name) else { return disc::Kind::Unknown };
            match list.iter().find(|(n, _, _)| base_name(n) == want) {
                Some((track, _, _)) => image(track),
                None => disc::Kind::Unknown,
            }
        }
        _ => disc::Kind::Unknown,
    }
}

/// Disco de PlayStation dentro do 7z: o id é o serial (PS2, PSP) ou o CRC da maior entrada.
fn disc_game(path: &Path, list: &[(String, u64, u32)], i: usize, console: Console) -> Result<Option<Game>> {
    let (inner, _, crc) = list[i].clone();
    let total = list.iter().map(|(_, s, _)| *s).fold(0u64, u64::saturating_add);
    let best = list.iter().max_by_key(|(_, s, _)| *s).map(|(_, _, c)| *c).unwrap_or(crc);
    let disc = match peek_disc(path, list, &inner) {
        disc::Kind::Ps(d) => Some(d),
        disc::Kind::Psp(p) => {
            let id = match p.serial.clone() {
                Some(s) if !p.homebrew => s,
                _ => format!("{best:08x}"),
            };
            let folder = Path::new(&inner).parent().and_then(|d| d.file_name()).map(|n| n.to_string_lossy().into_owned());
            let name = crate::psp_name(stem_of(&base_name(&inner)), &p, folder.as_deref());
            return Ok(Some(make_game(id, &name, Console::Psp, path, Some(inner), total)));
        }
        disc::Kind::Other(c) => return Err(Error::OtherConsole(c)),
        disc::Kind::NotGame => return Ok(None),
        disc::Kind::Unknown if sniff::AMBIGUOUS.contains(&ext_of_name(&inner).as_str()) => return Ok(None),
        disc::Kind::Unknown => None,
    };
    let console = crate::apply_disc(console, disc.as_ref());
    let id = match disc.and_then(|d| d.serial) {
        Some(serial) if console == Console::Ps2 => serial,
        _ => format!("{best:08x}"),
    };
    Ok(Some(make_game(id, stem_of(&base_name(&inner)), console, path, Some(inner), total)))
}

/// Nada com extensão de jogo: a maior entrada genérica, reconhecida pelo conteúdo.
fn by_content(path: &Path, list: &[(String, u64, u32)]) -> Result<Option<Game>> {
    let Some(i) = largest_ambiguous(list) else { return Ok(None) };
    let (inner, size, _) = &list[i];
    let head = with_entry(path, inner, |rd| {
        let mut v = Vec::new();
        rd.take(sniff::HEAD as u64).read_to_end(&mut v).ok().map(|_| v)
    })
    .unwrap_or_default();
    match sniff::cart(&head) {
        Some(sniff::Cart::Ours(c)) if *size <= MAX_ROM => {
            let mut rom = with_entry(path, inner, |rd| {
                let mut v = Vec::new();
                rd.take(MAX_ROM).read_to_end(&mut v).ok().map(|_| v)
            })
            .ok_or_else(|| Error::SevenZip(format!("não deu para ler {inner}")))?;
            let id = crate::content_crc(c, &mut rom);
            Ok(Some(make_game(id, stem_of(&base_name(inner)), c, path, Some(inner.clone()), *size)))
        }
        Some(sniff::Cart::Ours(_)) => Ok(None),
        Some(sniff::Cart::Other(c)) => Err(Error::OtherConsole(c)),
        None => disc_game(path, list, i, Console::Ps1),
    }
}

pub(crate) fn identify(path: &Path) -> Result<Option<Game>> {
    let r = open(path)?;
    let list = entries(&r);
    drop(r);
    let Some((i, console)) = pick(&list) else { return by_content(path, &list) };
    let (inner, size, crc) = list[i].clone();
    let name = stem_of(&base_name(&inner)).to_string();
    if matches!(console, Console::Ps1 | Console::Ps2 | Console::Psp) {
        return disc_game(path, &list, i, console);
    }
    // cartuchos: o CRC do próprio 7z; SNES com cabeçalho e N64 fora de ordem precisam ler
    let id = if (console == Console::Snes && size % 1024 == 512) || console == Console::N64 || crc == 0 {
        let mut rom = with_entry(path, &inner, |rd| {
            let mut v = Vec::new();
            rd.take(MAX_ROM).read_to_end(&mut v).ok().map(|_| v)
        })
        .ok_or_else(|| Error::SevenZip(format!("não deu para ler {inner}")))?;
        crate::content_crc(console, &mut rom)
    } else {
        format!("{crc:08x}")
    };
    Ok(Some(make_game(id, &name, console, path, Some(inner), size)))
}

/// Extrai o jogo para `cache_dir/<chave>/` (tudo junto: um .cue precisa das faixas) e devolve
/// o caminho do arquivo principal. Reaproveita o que já foi extraído.
pub(crate) fn materialize(path: &Path, cache_dir: &Path) -> Result<PathBuf> {
    let r = open(path)?;
    let list = entries(&r);
    drop(r);
    let Some(i) = pick(&list).map(|(i, _)| i).or_else(|| largest_ambiguous(&list)) else {
        return Err(Error::EmptyArchive(path.to_path_buf()));
    };
    let main = safe_base(&list[i].0).ok_or_else(|| Error::EmptyArchive(path.to_path_buf()))?;
    let mut key = crc32fast::Hasher::new();
    for (name, size, crc) in &list {
        key.update(name.as_bytes());
        key.update(&crc.to_le_bytes());
        key.update(&size.to_le_bytes());
    }
    let dir = cache_dir.join(format!("7z-{:08x}", key.finalize()));
    let done = |name: &str, size: u64| safe_base(name).is_some_and(|b| dir.join(b).metadata().is_ok_and(|m| m.is_file() && m.len() == size));
    if list.iter().all(|(n, s, _)| done(n, *s)) {
        return Ok(dir.join(main));
    }
    std::fs::create_dir_all(&dir)?;
    let mut r = open(path)?;
    let mut err = None;
    r.for_each_entries(|e, rd| {
        if !e.has_stream || e.is_directory || done(&e.name, e.size) {
            return Ok(true);
        }
        let Some(base) = safe_base(&e.name) else { return Ok(true) };
        // achata as pastas internas, como no zip: o .cue referencia as faixas pelo nome
        let mut rd = rd;
        if let Err(x) = extract_to(&mut rd, &dir, &base) {
            err = Some(x);
            return Ok(false);
        }
        Ok(true)
    })
    .map_err(|e| Error::SevenZip(e.to_string()))?;
    if let Some(e) = err {
        return Err(e.into());
    }
    Ok(dir.join(main))
}
