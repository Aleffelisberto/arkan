//! Olha dentro de discos de PlayStation para saber se são de PS1, PS2 ou PSP.
//!
//! Os três dividem formatos (.cue/.bin, .chd, .iso, .cso, .pbp). O `SYSTEM.CNF`
//! na raiz do disco resolve PS1 e PS2: `BOOT2 = cdrom0:\SLUS_209.46;1` é PS2 e
//! `BOOT = cdrom:\SCUS_944.26;1` é PS1. O código do jogo (SLUS-20946) vira o id.
//! O UMD do PSP tem `PSP_GAME/PARAM.SFO` (código e nome do jogo) e `UMD_DATA.BIN`.
//!
//! No .chd os dados vêm comprimidos; ali só os metadados dizem se é DVD (PS2 ou PSP)
//! ou CD (quase sempre PS1). O .cso (CISO) é comprimido por blocos, e dá para ler só os
//! do começo. O .pbp (EBOOT) traz o PARAM.SFO no cabeçalho: categoria "ME" é jogo de PS1
//! vendido para o PSP; o resto é do próprio PSP.

use std::fs::File;
use std::io::{self, Read, Seek, SeekFrom};
use std::path::{Component, Path};

#[derive(Debug, PartialEq, Eq)]
pub struct Disc {
    pub ps2: bool,
    /// Código do jogo, ex.: "SLUS-20946".
    pub serial: Option<String>,
}

/// Jogo de PSP: o que o PARAM.SFO diz.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Psp {
    /// Código do jogo, ex.: "ULUS-10041".
    pub serial: Option<String>,
    /// Nome do jogo (TITLE), ex.: "Lumines".
    pub title: Option<String>,
    /// Homebrew (categoria "MG"): o código costuma ser o mesmo em todos (o padrão do SDK).
    pub homebrew: bool,
}

/// Imagem com setores de `sector` bytes, com os 2048 bytes de dados a partir de `offset`.
struct Image<R> {
    r: R,
    sector: u64,
    offset: u64,
}

impl<R: Read + Seek> Image<R> {
    fn read(&mut self, lba: u32) -> Option<[u8; 2048]> {
        let mut buf = [0u8; 2048];
        let pos = (lba as u64).checked_mul(self.sector)?.checked_add(self.offset)?;
        self.r.seek(SeekFrom::Start(pos)).ok()?;
        self.r.read_exact(&mut buf).ok()?;
        Some(buf)
    }

    /// O descritor de volume primário (setor 16) começa com 1 "CD001".
    fn is_iso9660(&mut self) -> bool {
        self.read(16).is_some_and(|s| &s[..6] == b"\x01CD001")
    }

    /// Extensão (setor inicial e tamanho) da raiz, pelo descritor de volume primário.
    fn root(&mut self) -> Option<Entry> {
        let pvd = self.read(16)?;
        let root = &pvd[156..190];
        Some(Entry { lba: u32::from_le_bytes(root[2..6].try_into().ok()?), len: u32::from_le_bytes(root[10..14].try_into().ok()?), dir: true })
    }

    /// Procura `want` (sem diferença de maiúsculas) dentro do diretório `dir`.
    /// O disco vem do usuário: qualquer campo pode estar corrompido, nada aqui pode dar panic.
    fn find(&mut self, dir: &Entry, want: &str) -> Option<Entry> {
        for n in 0..dir.len.div_ceil(2048).min(16) {
            let sec = self.read(dir.lba.checked_add(n)?)?;
            let mut i = 0;
            while i < 2048 {
                let rec_len = sec[i] as usize;
                if rec_len == 0 || i + rec_len > 2048 {
                    break; // o resto do setor é preenchimento
                }
                // registro menor que o cabeçalho fixo (33 bytes) + 1 de nome: corrompido
                if rec_len < 34 {
                    break;
                }
                let rec = &sec[i..i + rec_len];
                let name_len = rec[32] as usize;
                if 33 + name_len <= rec.len() {
                    let name = String::from_utf8_lossy(&rec[33..33 + name_len]).to_uppercase();
                    if name.split(';').next() == Some(want) {
                        return Some(Entry {
                            lba: u32::from_le_bytes(rec[2..6].try_into().ok()?),
                            len: u32::from_le_bytes(rec[10..14].try_into().ok()?),
                            dir: rec[25] & 2 != 0,
                        });
                    }
                }
                i += rec_len;
            }
        }
        None
    }

    /// Começo de um arquivo, até `cap` bytes.
    fn contents(&mut self, e: &Entry, cap: usize) -> Option<Vec<u8>> {
        let flen = (e.len as usize).min(cap);
        let mut out = Vec::with_capacity(flen);
        for k in 0..flen.div_ceil(2048) as u32 {
            out.extend_from_slice(&self.read(e.lba.checked_add(k)?)?);
        }
        out.truncate(flen);
        Some(out)
    }

    /// Conteúdo de um arquivo na raiz do disco (até 4 KB, o bastante para o SYSTEM.CNF).
    fn root_file(&mut self, want: &str) -> Option<Vec<u8>> {
        let root = self.root()?;
        let e = self.find(&root, want)?;
        self.contents(&e, 4096)
    }

    /// UMD de PSP: o PVD diz "PSP GAME" como sistema, ou a raiz tem `PSP_GAME` ou
    /// `UMD_DATA.BIN`. O PARAM.SFO dá o código e o nome; sem ele, o código vem do
    /// `UMD_DATA.BIN` ("ULUS-10041|...").
    fn psp(&mut self) -> Option<Psp> {
        let system = self.read(16).map(|p| p[8..40].to_vec()).unwrap_or_default();
        let marked = system.starts_with(b"PSP GAME");
        let root = self.root()?;
        let game = self.find(&root, "PSP_GAME").filter(|e| e.dir);
        let umd = self.find(&root, "UMD_DATA.BIN").filter(|e| !e.dir);
        if !marked && game.is_none() && umd.is_none() {
            return None;
        }
        let mut out = game
            .and_then(|g| self.find(&g, "PARAM.SFO"))
            .and_then(|e| self.contents(&e, 64 * 1024))
            .and_then(|b| parse_sfo(&b))
            .map(|s| s.psp())
            .unwrap_or_default();
        if out.serial.is_none() {
            let id = umd.and_then(|e| self.contents(&e, 64)).unwrap_or_default();
            let id = String::from_utf8_lossy(&id);
            out.serial = id.split('|').next().and_then(|s| psp_serial(&s.replace('-', "")));
        }
        Some(out)
    }
}

/// Uma entrada de diretório ISO 9660: onde começa, tamanho e se é pasta.
struct Entry {
    lba: u32,
    len: u32,
    dir: bool,
}

/// Lê o SYSTEM.CNF de uma imagem, tentando os formatos de setor comuns
/// (2048 puro, 2352 em Mode 2 e em Mode 1).
#[cfg(test)]
pub fn from_image<R: Read + Seek>(r: R) -> Option<Disc> {
    match kind(r) {
        Kind::Ps(d) => Some(d),
        _ => None,
    }
}

/// O que um disco é, olhando o conteúdo (não o nome do arquivo).
#[derive(Debug, PartialEq, Eq)]
pub enum Kind {
    /// jogo de PlayStation (PS1 ou PS2)
    Ps(Disc),
    /// jogo de PSP (UMD ou EBOOT)
    Psp(Psp),
    /// jogo de um console que o Arkan não tem (nome para mostrar)
    Other(&'static str),
    /// disco que dá para ler, mas não é jogo (instalador, filmes, arquivos)
    NotGame,
    /// não deu para ler como disco: fica com o que a extensão diz
    Unknown,
}

/// Olha o disco: cabeçalho de GameCube/Wii, de EBOOT.PBP e de .cso, ISO 9660 nos três
/// formatos de setor comuns (2048 puro, 2352 em Mode 2 e em Mode 1) e, dentro dele, o que
/// tem na raiz.
pub fn kind<R: Read + Seek>(mut r: R) -> Kind {
    let mut h = [0u8; 0x20];
    // GameCube e Wii não usam ISO 9660: o número mágico fica no cabeçalho
    if r.seek(SeekFrom::Start(0)).is_ok() && r.read_exact(&mut h).is_ok() {
        if h[0x1C..0x20] == [0xC2, 0x33, 0x9F, 0x3D] {
            return Kind::Other("GameCube");
        }
        if h[0x18..0x1C] == [0x5D, 0x1C, 0x9E, 0xA3] {
            return Kind::Other("Wii");
        }
    }
    // EBOOT.PBP: o PARAM.SFO vem logo no cabeçalho
    if h[..4] == *b"\0PBP" {
        return pbp_kind(r);
    }
    // .cso (CISO): disco comprimido em blocos; olha o disco de dentro
    if h[..4] == *b"CISO" {
        return Ciso::new(r).map(image_kind).unwrap_or(Kind::Unknown);
    }
    image_kind(r)
}

/// O sistema de arquivos do disco (ISO 9660) e o que tem nele.
fn image_kind<R: Read + Seek>(r: R) -> Kind {
    let mut r = Some(r);
    for (sector, offset) in [(2048, 0), (2352, 24), (2352, 16)] {
        let Some(f) = r.take() else { return Kind::Unknown };
        let mut img = Image { r: f, sector, offset };
        if img.is_iso9660() {
            if let Some(cnf) = img.root_file("SYSTEM.CNF") {
                return Kind::Ps(parse_system_cnf(&String::from_utf8_lossy(&cnf)));
            }
            // os primeiros jogos de PS1 não têm SYSTEM.CNF: o console roda o PSX.EXE
            if img.root_file("PSX.EXE").is_some() {
                return Kind::Ps(Disc { ps2: false, serial: None });
            }
            if let Some(p) = img.psp() {
                return Kind::Psp(p);
            }
            return Kind::NotGame;
        }
        r = Some(img.r);
    }
    Kind::Unknown
}

/// `kind` de um arquivo no disco.
pub fn kind_of(path: &Path) -> Kind {
    open_regular(path).map(kind).unwrap_or(Kind::Unknown)
}

/// Abre só arquivos comuns: um FIFO ou dispositivo com nome de jogo travaria a busca para sempre.
fn open_regular(path: &Path) -> Option<File> {
    if !std::fs::metadata(path).ok()?.is_file() {
        return None;
    }
    File::open(path).ok()
}

#[cfg(test)]
pub fn read_iso(path: &Path) -> Option<Disc> {
    from_image(open_regular(path)?)
}

/// Nome do arquivo da primeira faixa (linha FILE) de um .cue. Só aceita caminhos
/// relativos sem "..": o .cue não pode apontar para fora da pasta dele.
pub fn cue_file(text: &str) -> Option<&str> {
    let line = text
        .lines()
        .map(str::trim)
        .find(|l| l.get(..5).is_some_and(|p| p.eq_ignore_ascii_case("FILE ")))?;
    let rest = line[5..].trim();
    let name = match rest.strip_prefix('"') {
        Some(rest) => rest.split('"').next()?,
        None => rest.split_whitespace().next()?,
    };
    let p = Path::new(name);
    let safe = !name.is_empty()
        && !name.starts_with(['/', '\\'])
        && !name.contains(':') // C:\... no Windows
        && p.components().all(|c| matches!(c, Component::Normal(_) | Component::CurDir))
        && !name.split(['/', '\\']).any(|c| c == "..");
    safe.then_some(name)
}

/// .cue: lê a primeira faixa (a de dados) indicada na linha FILE.
pub fn read_cue(path: &Path) -> Option<Disc> {
    match cue_kind(path) {
        Kind::Ps(d) => Some(d),
        _ => None,
    }
}

/// `kind` da faixa de dados de um .cue.
pub fn cue_kind(path: &Path) -> Kind {
    let Some(track) = cue_track(path) else { return Kind::Unknown };
    kind_of(&track)
}

/// Caminho da primeira faixa (a de dados) que o .cue pede.
pub fn cue_track(path: &Path) -> Option<std::path::PathBuf> {
    let mut text = String::new();
    // .cue de verdade tem poucos KB; limita para não ler um arquivo enorme renomeado
    open_regular(path)?.take(64 * 1024).read_to_string(&mut text).ok()?;
    Some(path.parent()?.join(cue_file(&text)?))
}

/// Todas as faixas (linhas FILE) de um .cue, para não listar cada .bin como outro jogo.
pub fn cue_files(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    for l in text.lines().map(str::trim) {
        if l.get(..5).is_some_and(|p| p.eq_ignore_ascii_case("FILE ")) {
            if let Some(name) = cue_file(l) {
                out.push(name.to_string());
            }
        }
    }
    out
}

pub fn read_chd(path: &Path) -> Option<Disc> {
    chd_from(open_regular(path)?)
}

/// .chd (v5): os metadados dizem se o disco é DVD (tag "DVD ") ou CD ("CHT2"...).
/// Só DVD responde: CD fica com o PS1, que é o caso comum.
pub fn chd_from<R: Read + Seek>(mut f: R) -> Option<Disc> {
    let mut head = [0u8; 124];
    f.read_exact(&mut head).ok()?;
    if &head[..8] != b"MComprHD" || u32::from_be_bytes(head[12..16].try_into().ok()?) != 5 {
        return None;
    }
    let mut next = u64::from_be_bytes(head[48..56].try_into().ok()?);
    for _ in 0..32 {
        if next == 0 {
            break;
        }
        let mut entry = [0u8; 16];
        f.seek(SeekFrom::Start(next)).ok()?;
        f.read_exact(&mut entry).ok()?;
        if &entry[..4] == b"DVD " {
            return Some(Disc { ps2: true, serial: None });
        }
        next = u64::from_be_bytes(entry[8..16].try_into().ok()?);
    }
    None
}

/// Leitor com `Seek` sobre um fluxo que só anda para a frente (uma entrada de .zip, que é
/// deflate): guarda o que já leu e só lê mais quando alguém pede além disso, até `cap` bytes.
/// O SYSTEM.CNF fica no começo do disco, então em geral bastam algumas dezenas de KB.
pub struct Prefix<R> {
    r: R,
    buf: Vec<u8>,
    pos: u64,
    cap: u64,
    eof: bool,
}

impl<R: Read> Prefix<R> {
    pub fn new(r: R, cap: u64) -> Self {
        Self { r, buf: Vec::new(), pos: 0, cap, eof: false }
    }
}

impl<R: Read> Read for Prefix<R> {
    fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
        if self.pos >= self.cap {
            return Ok(0); // além do limite: nem lê o fluxo até lá
        }
        let want = self.pos.saturating_add(out.len() as u64).min(self.cap);
        if want > self.buf.len() as u64 && !self.eof {
            let need = want - self.buf.len() as u64;
            let got = (&mut self.r).take(need).read_to_end(&mut self.buf)?;
            self.eof = (got as u64) < need;
        }
        let len = self.buf.len() as u64;
        if self.pos >= len {
            return Ok(0);
        }
        let start = self.pos as usize;
        let n = out.len().min((len - self.pos) as usize);
        out[..n].copy_from_slice(&self.buf[start..start + n]);
        self.pos += n as u64;
        Ok(n)
    }
}

impl<R: Read> Seek for Prefix<R> {
    fn seek(&mut self, to: SeekFrom) -> io::Result<u64> {
        self.pos = match to {
            SeekFrom::Start(n) => n,
            SeekFrom::Current(d) => self.pos.checked_add_signed(d).ok_or(io::ErrorKind::InvalidInput)?,
            // o tamanho do fluxo não é conhecido sem ler tudo
            SeekFrom::End(_) => return Err(io::ErrorKind::Unsupported.into()),
        };
        Ok(self.pos)
    }
}

/// `BOOT2 = cdrom0:\SLUS_209.46;1` → PS2, "SLUS-20946".
fn parse_system_cnf(cnf: &str) -> Disc {
    let mut out = Disc { ps2: false, serial: None };
    for line in cnf.lines() {
        let Some((key, value)) = line.split_once('=') else { continue };
        let key = key.trim().to_uppercase();
        if key != "BOOT" && key != "BOOT2" {
            continue;
        }
        out.ps2 = key == "BOOT2";
        let file = value.trim().rsplit(['\\', ':', '/']).next().unwrap_or("");
        let file = file.split(';').next().unwrap_or("").trim();
        // SLUS_209.46 → SLUS-20946 (como o Redump e o GameDB do PCSX2 escrevem)
        let serial: String = file.replace('_', "-").chars().filter(|c| *c != '.').collect::<String>().to_uppercase();
        // em bytes: o from_utf8_lossy pode ter posto U+FFFD e `serial[..4]` cairia no meio dele
        let b = serial.as_bytes();
        let valid = serial.is_ascii() && b.len() >= 9 && b[..4].iter().all(u8::is_ascii_alphabetic) && b[4] == b'-';
        out.serial = valid.then_some(serial);
        if out.ps2 {
            break;
        }
    }
    out
}

/// O que interessa de um PARAM.SFO (a ficha do jogo de PSP).
#[derive(Debug, Default, PartialEq, Eq)]
struct Sfo {
    category: Option<String>,
    disc_id: Option<String>,
    title: Option<String>,
}

impl Sfo {
    fn psp(self) -> Psp {
        let homebrew = self.category.as_deref() == Some("MG");
        Psp { serial: self.disc_id.as_deref().and_then(psp_serial), title: self.title, homebrew }
    }
}

/// PARAM.SFO: "\0PSF", versão, início da tabela de chaves e da de dados, e as entradas
/// (16 bytes cada) logo depois. Só os textos que o Arkan usa; o resto é ignorado.
fn parse_sfo(b: &[u8]) -> Option<Sfo> {
    let u16_at = |i: usize| b.get(i..i + 2).map(|x| u16::from_le_bytes([x[0], x[1]]) as usize);
    let u32_at = |i: usize| b.get(i..i + 4).map(|x| u32::from_le_bytes([x[0], x[1], x[2], x[3]]) as usize);
    if b.get(..4) != Some(b"\0PSF") {
        return None;
    }
    let (keys, data, n) = (u32_at(8)?, u32_at(12)?, u32_at(16)?);
    let mut out = Sfo::default();
    for k in 0..n.min(64) {
        let e = 20 + k * 16;
        let (key_off, fmt, len, off) = (u16_at(e)?, u16_at(e + 2)?, u32_at(e + 4)?, u32_at(e + 12)?);
        // 0x0204: texto terminado em zero; 0x0004: texto sem o zero
        if fmt != 0x0204 && fmt != 0x0004 {
            continue;
        }
        let key_at = keys.checked_add(key_off)?;
        let key = b.get(key_at..)?.split(|c| *c == 0).next()?;
        let start = data.checked_add(off)?;
        let Some(raw) = b.get(start..start.saturating_add(len.min(512))) else { continue };
        let text = String::from_utf8_lossy(raw.split(|c| *c == 0).next().unwrap_or_default()).trim().to_string();
        if text.is_empty() {
            continue;
        }
        match key {
            b"CATEGORY" => out.category = Some(text),
            b"DISC_ID" => out.disc_id = Some(text),
            b"TITLE" => out.title = Some(text),
            _ => {}
        }
    }
    Some(out)
}

/// "ULUS10041" → "ULUS-10041" (como o Redump escreve). Outros formatos ficam de fora.
fn psp_serial(id: &str) -> Option<String> {
    let b = id.trim().as_bytes();
    (b.len() == 9 && b[..4].iter().all(u8::is_ascii_alphabetic) && b[4..].iter().all(u8::is_ascii_digit))
        .then(|| format!("{}-{}", String::from_utf8_lossy(&b[..4]).to_uppercase(), String::from_utf8_lossy(&b[4..])))
}

/// EBOOT.PBP: cabeçalho "\0PBP", versão e oito posições; o PARAM.SFO vai da primeira à
/// segunda. Categoria "ME" é jogo de PS1 (os clássicos vendidos para o PSP); o resto, PSP.
pub fn pbp_kind<R: Read + Seek>(mut r: R) -> Kind {
    let mut h = [0u8; 40];
    if r.seek(SeekFrom::Start(0)).is_err() || r.read_exact(&mut h).is_err() || h[..4] != *b"\0PBP" {
        return Kind::Unknown;
    }
    let at = |i: usize| u32::from_le_bytes([h[i], h[i + 1], h[i + 2], h[i + 3]]) as u64;
    let (start, end) = (at(8), at(12));
    let mut sfo = Vec::new();
    if end <= start || r.seek(SeekFrom::Start(start)).is_err() || (&mut r).take((end - start).min(64 * 1024)).read_to_end(&mut sfo).is_err() {
        return Kind::Unknown;
    }
    match parse_sfo(&sfo) {
        Some(s) if s.category.as_deref() == Some("ME") => Kind::Ps(Disc { ps2: false, serial: s.disc_id.as_deref().and_then(psp_serial) }),
        Some(s) => Kind::Psp(s.psp()),
        None => Kind::Unknown,
    }
}

/// `kind` de um .pbp no disco.
pub fn pbp_kind_of(path: &Path) -> Kind {
    open_regular(path).map(pbp_kind).unwrap_or(Kind::Unknown)
}

/// Leitor de .cso (CISO v0/v1): o disco em blocos, cada um comprimido com deflate (sem
/// cabeçalho zlib) ou guardado como está (bit mais alto do índice). Lê só os blocos que
/// alguém pede, e guarda o último: o sistema de arquivos do UMD fica nos primeiros.
pub struct Ciso<R> {
    r: R,
    total: u64,
    block: u64,
    align: u32,
    index: Vec<u32>,
    pos: u64,
    cached: Option<(u64, Vec<u8>)>,
}

impl<R: Read + Seek> Ciso<R> {
    pub fn new(mut r: R) -> Option<Self> {
        let mut h = [0u8; 24];
        r.seek(SeekFrom::Start(0)).ok()?;
        r.read_exact(&mut h).ok()?;
        if h[..4] != *b"CISO" || h[20] > 1 {
            return None; // o v2 mistura LZ4; ninguém usa no PSP
        }
        let total = u64::from_le_bytes(h[8..16].try_into().ok()?);
        let block = u32::from_le_bytes(h[16..20].try_into().ok()?) as u64;
        let align = h[21] as u32;
        if !(2048..=1 << 20).contains(&block) || total == 0 || align > 16 {
            return None;
        }
        // só o índice dos primeiros 64 MB de disco: identificar não precisa de mais
        let blocks = total.div_ceil(block).min((64 << 20) / block) as usize + 1;
        r.seek(SeekFrom::Start(24)).ok()?;
        let mut raw = Vec::new();
        (&mut r).take(blocks as u64 * 4).read_to_end(&mut raw).ok()?;
        let index: Vec<u32> = raw.as_chunks::<4>().0.iter().map(|c| u32::from_le_bytes(*c)).collect();
        (index.len() >= 2).then_some(Self { r, total, block, align, index, pos: 0, cached: None })
    }

    fn load(&mut self, n: u64) -> io::Result<&[u8]> {
        if self.cached.as_ref().is_none_or(|(c, _)| *c != n) {
            let i = n as usize;
            let (a, b) = match (self.index.get(i), self.index.get(i + 1)) {
                (Some(a), Some(b)) => (*a, *b),
                _ => return Err(io::ErrorKind::UnexpectedEof.into()),
            };
            let start = ((a & 0x7FFF_FFFF) as u64) << self.align;
            let end = ((b & 0x7FFF_FFFF) as u64) << self.align;
            let len = end.checked_sub(start).ok_or(io::ErrorKind::InvalidData)?.min(self.block * 2);
            self.r.seek(SeekFrom::Start(start))?;
            let mut raw = Vec::with_capacity(len as usize);
            (&mut self.r).take(len).read_to_end(&mut raw)?;
            let data = if a & 0x8000_0000 != 0 {
                raw.truncate(self.block as usize);
                raw
            } else {
                let mut out = Vec::with_capacity(self.block as usize);
                flate2::read::DeflateDecoder::new(&raw[..]).take(self.block).read_to_end(&mut out)?;
                out
            };
            self.cached = Some((n, data));
        }
        Ok(self.cached.as_ref().map(|(_, d)| d.as_slice()).unwrap_or_default())
    }
}

impl<R: Read + Seek> Read for Ciso<R> {
    fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
        if self.pos >= self.total || out.is_empty() {
            return Ok(0);
        }
        let (n, off) = (self.pos / self.block, (self.pos % self.block) as usize);
        let data = self.load(n)?;
        let got = data.len().saturating_sub(off).min(out.len());
        if got == 0 {
            return Ok(0);
        }
        out[..got].copy_from_slice(&data[off..off + got]);
        self.pos += got as u64;
        Ok(got)
    }
}

impl<R: Read + Seek> Seek for Ciso<R> {
    fn seek(&mut self, to: SeekFrom) -> io::Result<u64> {
        self.pos = match to {
            SeekFrom::Start(n) => n,
            SeekFrom::Current(d) => self.pos.checked_add_signed(d).ok_or(io::ErrorKind::InvalidInput)?,
            SeekFrom::End(d) => self.total.checked_add_signed(d).ok_or(io::ErrorKind::InvalidInput)?,
        };
        Ok(self.pos)
    }
}

/// .chd: CD fica com o PS1; DVD é PS2 ou PSP, e sem descomprimir não dá para saber. O PSP
/// fica para os DVDs numa pasta que diz "PSP" (ex.: `roms/psp`, "Sony - PlayStation
/// Portable"), que é como quem tem as duas coleções costuma separar; o resto, PS2.
pub fn chd_kind<R: Read + Seek>(r: R, path: &Path) -> Kind {
    match chd_from(r) {
        Some(d) if d.ps2 && psp_folder(path) => Kind::Psp(Psp::default()),
        Some(d) => Kind::Ps(d),
        None => Kind::Unknown,
    }
}

/// Uma das três pastas acima do arquivo tem "PSP" ou "PlayStation Portable" no nome.
pub fn psp_folder(path: &Path) -> bool {
    path.ancestors().skip(1).take(3).filter_map(|p| p.file_name()).any(|n| {
        let n = n.to_string_lossy().to_lowercase();
        let words: Vec<&str> = n.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).collect();
        words.contains(&"psp") || (words.contains(&"playstation") && words.contains(&"portable"))
    })
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use std::io::Write;

    /// ISO 9660 mínima: PVD no setor 16, raiz no 18 com um SYSTEM.CNF no 19.
    pub(crate) fn iso(cnf: &str, sector: usize, offset: usize) -> Vec<u8> {
        iso_with("SYSTEM.CNF", cnf, sector, offset)
    }

    /// Imagem ISO 9660 mínima com um único arquivo `file` na raiz.
    pub(crate) fn iso_with(file: &str, cnf: &str, sector: usize, offset: usize) -> Vec<u8> {
        let name = format!("{file};1");
        let name = name.as_bytes();
        let mut data = vec![[0u8; 2048]; 20];
        data[16][..6].copy_from_slice(b"\x01CD001");
        let root = &mut data[16][156..190];
        root[0] = 34;
        root[2..6].copy_from_slice(&18u32.to_le_bytes());
        root[10..14].copy_from_slice(&2048u32.to_le_bytes());
        let rec_len = 33 + name.len() + 1;
        let rec = &mut data[18][..rec_len];
        rec[0] = rec_len as u8;
        rec[2..6].copy_from_slice(&19u32.to_le_bytes());
        rec[10..14].copy_from_slice(&(cnf.len() as u32).to_le_bytes());
        rec[32] = name.len() as u8;
        rec[33..33 + name.len()].copy_from_slice(name);
        data[19][..cnf.len()].copy_from_slice(cnf.as_bytes());
        let mut out = vec![0u8; 20 * sector];
        for (i, s) in data.iter().enumerate() {
            out[i * sector + offset..i * sector + offset + 2048].copy_from_slice(s);
        }
        out
    }

    /// PARAM.SFO com os textos dados (formato 0x0204, terminados em zero).
    pub(crate) fn sfo(fields: &[(&str, &str)]) -> Vec<u8> {
        let mut keys = Vec::new();
        let mut data = Vec::new();
        let mut entries = Vec::new();
        for (k, v) in fields {
            let (ko, dof) = (keys.len() as u16, data.len() as u32);
            keys.extend_from_slice(k.as_bytes());
            keys.push(0);
            let len = v.len() as u32 + 1;
            let max = len.next_multiple_of(4);
            data.extend_from_slice(v.as_bytes());
            data.resize(data.len() + (max - len + 1) as usize, 0);
            entries.extend_from_slice(&ko.to_le_bytes());
            entries.extend_from_slice(&0x0204u16.to_le_bytes());
            entries.extend_from_slice(&len.to_le_bytes());
            entries.extend_from_slice(&max.to_le_bytes());
            entries.extend_from_slice(&dof.to_le_bytes());
        }
        keys.resize(keys.len().next_multiple_of(4), 0);
        let key_start = 20 + entries.len() as u32;
        let data_start = key_start + keys.len() as u32;
        let mut out = b"\0PSF".to_vec();
        out.extend_from_slice(&0x0101u32.to_le_bytes());
        out.extend_from_slice(&key_start.to_le_bytes());
        out.extend_from_slice(&data_start.to_le_bytes());
        out.extend_from_slice(&(fields.len() as u32).to_le_bytes());
        out.extend(entries);
        out.extend(keys);
        out.extend(data);
        out
    }

    /// Registro de diretório ISO 9660 (pasta ou arquivo).
    fn record(name: &str, lba: u32, len: u32, dir: bool) -> Vec<u8> {
        let name = if dir { name.to_string() } else { format!("{name};1") };
        let mut rec = vec![0u8; 33 + name.len() + 1];
        rec[0] = rec.len() as u8;
        rec[2..6].copy_from_slice(&lba.to_le_bytes());
        rec[10..14].copy_from_slice(&len.to_le_bytes());
        rec[25] = if dir { 2 } else { 0 };
        rec[32] = name.len() as u8;
        rec[33..33 + name.len()].copy_from_slice(name.as_bytes());
        rec
    }

    /// UMD de PSP mínimo: PVD ("PSP GAME" se `marked`), raiz com `PSP_GAME/PARAM.SFO` e
    /// `UMD_DATA.BIN`. Sem `sfo`, a pasta fica vazia.
    pub(crate) fn umd(sfo: Option<&[u8]>, umd_data: &str, marked: bool) -> Vec<u8> {
        let mut data = vec![[0u8; 2048]; 24];
        data[16][..6].copy_from_slice(b"\x01CD001");
        if marked {
            data[16][8..16].copy_from_slice(b"PSP GAME");
        }
        let root = &mut data[16][156..190];
        root[0] = 34;
        root[2..6].copy_from_slice(&18u32.to_le_bytes());
        root[10..14].copy_from_slice(&2048u32.to_le_bytes());
        let mut dir = record("PSP_GAME", 19, 2048, true);
        dir.extend(record("UMD_DATA.BIN", 21, umd_data.len() as u32, false));
        data[18][..dir.len()].copy_from_slice(&dir);
        if let Some(sfo) = sfo {
            let rec = record("PARAM.SFO", 20, sfo.len() as u32, false);
            data[19][..rec.len()].copy_from_slice(&rec);
            data[20][..sfo.len()].copy_from_slice(sfo);
        }
        data[21][..umd_data.len()].copy_from_slice(umd_data.as_bytes());
        data.concat()
    }

    /// EBOOT.PBP mínimo: cabeçalho, PARAM.SFO e um "programa" qualquer.
    pub(crate) fn pbp(sfo: &[u8]) -> Vec<u8> {
        let mut out = b"\0PBP".to_vec();
        out.extend_from_slice(&0x10000u32.to_le_bytes());
        let start = 40u32;
        let end = start + sfo.len() as u32;
        out.extend_from_slice(&start.to_le_bytes());
        for _ in 0..7 {
            out.extend_from_slice(&end.to_le_bytes());
        }
        out.extend_from_slice(sfo);
        out.extend_from_slice(&[0x7f, b'E', b'L', b'F', 0, 0, 0, 0]);
        out
    }

    /// .cso (CISO v1) de uma imagem: blocos de 2048 comprimidos, um a cada três guardado cru.
    pub(crate) fn cso(img: &[u8]) -> Vec<u8> {
        use flate2::write::DeflateEncoder;
        let blocks: Vec<&[u8]> = img.chunks(2048).collect();
        let header = 24 + (blocks.len() + 1) * 4;
        let mut body = Vec::new();
        let mut index = Vec::new();
        for (i, b) in blocks.iter().enumerate() {
            let pos = (header + body.len()) as u32;
            if i % 3 == 2 {
                index.push(pos | 0x8000_0000);
                body.extend_from_slice(b);
            } else {
                index.push(pos);
                let mut e = DeflateEncoder::new(Vec::new(), flate2::Compression::default());
                e.write_all(b).unwrap();
                body.extend(e.finish().unwrap());
            }
        }
        index.push((header + body.len()) as u32);
        let mut out = b"CISO".to_vec();
        out.extend_from_slice(&24u32.to_le_bytes());
        out.extend_from_slice(&(img.len() as u64).to_le_bytes());
        out.extend_from_slice(&2048u32.to_le_bytes());
        out.extend_from_slice(&[1, 0, 0, 0]);
        for i in index {
            out.extend_from_slice(&i.to_le_bytes());
        }
        out.extend(body);
        out
    }

    /// Cabeçalho de .chd v5 com uma entrada de metadados (`DVD ` ou `CHT2`).
    pub(crate) fn chd(tag: &[u8; 4]) -> Vec<u8> {
        let mut out = vec![0u8; 124];
        out[..8].copy_from_slice(b"MComprHD");
        out[12..16].copy_from_slice(&5u32.to_be_bytes());
        out[48..56].copy_from_slice(&124u64.to_be_bytes());
        out.extend_from_slice(tag);
        out.extend_from_slice(&[0u8; 12]);
        out
    }

    #[test]
    fn psp_umd_iso() {
        let s = sfo(&[("CATEGORY", "UG"), ("DISC_ID", "ULUS10041"), ("TITLE", "Jogo de Teste")]);
        let want = Psp { serial: Some("ULUS-10041".into()), title: Some("Jogo de Teste".into()), homebrew: false };
        assert_eq!(kind(io::Cursor::new(umd(Some(&s), "ULUS-10041|0001|0001|G", true))), Kind::Psp(want));
        // sem PARAM.SFO: o código vem do UMD_DATA.BIN
        let k = kind(io::Cursor::new(umd(None, "ULES-00151|0001|0001|G", false)));
        assert_eq!(k, Kind::Psp(Psp { serial: Some("ULES-00151".into()), title: None, homebrew: false }));
        // PS1 e PS2 continuam iguais
        assert!(matches!(kind(io::Cursor::new(iso("BOOT2 = cdrom0:\\SLUS_209.46;1\n", 2048, 0))), Kind::Ps(Disc { ps2: true, .. })));
        assert!(matches!(kind(io::Cursor::new(iso("BOOT = cdrom:\\SCUS_944.26;1\n", 2352, 24))), Kind::Ps(Disc { ps2: false, .. })));
    }

    #[test]
    fn cso_is_read_by_blocks() {
        let s = sfo(&[("CATEGORY", "UG"), ("DISC_ID", "NPJH50001"), ("TITLE", "Comprimido")]);
        let img = umd(Some(&s), "NPJH-50001|0001", true);
        let c = cso(&img);
        // o leitor devolve a imagem inteira, igual, de qualquer ponto
        let mut r = Ciso::new(io::Cursor::new(&c)).unwrap();
        let mut back = Vec::new();
        r.read_to_end(&mut back).unwrap();
        assert_eq!(back, img);
        r.seek(SeekFrom::Start(20 * 2048 + 5)).unwrap();
        let mut b = [0u8; 4];
        r.read_exact(&mut b).unwrap();
        assert_eq!(b, img[20 * 2048 + 5..20 * 2048 + 9]);
        assert!(matches!(kind(io::Cursor::new(&c)), Kind::Psp(Psp { serial: Some(ref x), .. }) if x == "NPJH-50001"));
        // .cso de PS2 continua PS2
        let ps2 = cso(&iso("BOOT2 = cdrom0:\\SLUS_209.46;1\n", 2048, 0));
        assert_eq!(kind(io::Cursor::new(ps2)), Kind::Ps(Disc { ps2: true, serial: Some("SLUS-20946".into()) }));
        // cortado ou estragado: não dá panic
        for cut in [0, 10, 30, c.len() / 2] {
            let _ = kind(io::Cursor::new(&c[..cut]));
        }
    }

    #[test]
    fn pbp_category() {
        let psp = pbp(&sfo(&[("CATEGORY", "MG"), ("DISC_ID", "UCJS10041"), ("TITLE", "Cubo")]));
        assert_eq!(kind(io::Cursor::new(&psp)), Kind::Psp(Psp { serial: Some("UCJS-10041".into()), title: Some("Cubo".into()), homebrew: true }));
        // clássico de PS1 vendido para o PSP
        let ps1 = pbp(&sfo(&[("CATEGORY", "ME"), ("DISC_ID", "SLUS00067"), ("TITLE", "Velho")]));
        assert_eq!(pbp_kind(io::Cursor::new(ps1)), Kind::Ps(Disc { ps2: false, serial: Some("SLUS-00067".into()) }));
        // cabeçalho estragado
        let mut bad = psp.clone();
        bad[8..12].copy_from_slice(&u32::MAX.to_le_bytes());
        assert_eq!(pbp_kind(io::Cursor::new(&bad)), Kind::Unknown);
        assert_eq!(pbp_kind(io::Cursor::new(&psp[..20])), Kind::Unknown);
        assert_eq!(parse_sfo(b"\0PSF\x01\x01\0\0\xff\xff\xff\xff"), None);
    }

    #[test]
    fn chd_dvd_by_folder() {
        let dvd = chd(b"DVD ");
        let k = |p: &str| chd_kind(io::Cursor::new(&dvd), Path::new(p));
        assert!(matches!(k("/jogos/PSP/Jogo.chd"), Kind::Psp(_)));
        assert!(matches!(k("/roms/Sony - PlayStation Portable/Jogo.chd"), Kind::Psp(_)));
        assert!(matches!(k("/jogos/ps2/Jogo.chd"), Kind::Ps(Disc { ps2: true, .. })));
        assert!(matches!(k("/jogos/pspotato/Jogo.chd"), Kind::Ps(Disc { ps2: true, .. })));
        // CD fica com o PS1 mesmo numa pasta de PSP
        assert!(matches!(chd_kind(io::Cursor::new(chd(b"CHT2")), Path::new("/psp/x.chd")), Kind::Unknown));
    }

    #[test]
    fn system_cnf() {
        let d = parse_system_cnf("BOOT2 = cdrom0:\\SLUS_209.46;1\r\nVER = 1.00\r\nVMODE = NTSC\r\n");
        assert_eq!(d, Disc { ps2: true, serial: Some("SLUS-20946".into()) });
        let d = parse_system_cnf("BOOT = cdrom:\\SCUS_944.26;1\nTCB = 4\n");
        assert_eq!(d, Disc { ps2: false, serial: Some("SCUS-94426".into()) });
    }

    #[test]
    fn iso_and_cue() {
        let dir = std::env::temp_dir().join(format!("arkan-disc-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("ps2.iso"), iso("BOOT2 = cdrom0:\\SLES_123.45;1\n", 2048, 0)).unwrap();
        assert_eq!(read_iso(&dir.join("ps2.iso")), Some(Disc { ps2: true, serial: Some("SLES-12345".into()) }));

        std::fs::write(dir.join("Jogo (USA).bin"), iso("BOOT = cdrom:\\SLUS_000.67;1\n", 2352, 24)).unwrap();
        let mut cue = File::create(dir.join("Jogo (USA).cue")).unwrap();
        writeln!(cue, "FILE \"Jogo (USA).bin\" BINARY\n  TRACK 01 MODE2/2352\n    INDEX 01 00:00:00").unwrap();
        assert_eq!(read_cue(&dir.join("Jogo (USA).cue")), Some(Disc { ps2: false, serial: Some("SLUS-00067".into()) }));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn short_record_and_truncated() {
        let mut img = iso("BOOT2 = cdrom0:\\SLUS_209.46;1\n", 2048, 0);
        // registro de diretório com tamanho 5: antes lia rec[32] fora do registro
        img[18 * 2048] = 5;
        assert_eq!(from_image(io::Cursor::new(&img)), None);
        // todos os tamanhos pequenos, e a imagem cortada em vários pontos
        for len in 1..34u8 {
            img[18 * 2048] = len;
            let _ = from_image(io::Cursor::new(&img));
        }
        let img = iso("BOOT2 = cdrom0:\\SLUS_209.46;1\n", 2048, 0);
        for cut in [0, 100, 16 * 2048 + 10, 18 * 2048 + 20, 19 * 2048 + 3] {
            let _ = from_image(io::Cursor::new(&img[..cut]));
        }
        // raiz apontando para o fim do espaço de LBA: sem overflow
        let mut img = iso("x", 2048, 0);
        img[16 * 2048 + 156 + 2..16 * 2048 + 156 + 6].copy_from_slice(&u32::MAX.to_le_bytes());
        img[16 * 2048 + 156 + 10..16 * 2048 + 156 + 14].copy_from_slice(&u32::MAX.to_le_bytes());
        assert_eq!(from_image(io::Cursor::new(&img)), None);
    }

    #[test]
    fn non_ascii_system_cnf() {
        // bytes inválidos viram U+FFFD (3 bytes): `serial[..4]` cortaria no meio de um caractere
        let mut cnf = b"BOOT2 = cdrom0:\\S".to_vec();
        cnf.extend_from_slice(&[0xff, 0xfe]);
        cnf.extend_from_slice(b"S_209.46;1\n");
        let d = parse_system_cnf(&String::from_utf8_lossy(&cnf));
        assert_eq!(d, Disc { ps2: true, serial: None });
        assert_eq!(parse_system_cnf("BOOT2 = cdrom0:\\ÁÉ_209.46;1").serial, None);
        assert_eq!(parse_system_cnf("BOOT = ").serial, None);
    }

    #[test]
    fn cue_paths() {
        assert_eq!(cue_file("FILE \"a b.bin\" BINARY"), Some("a b.bin"));
        assert_eq!(cue_file("file x.bin BINARY"), Some("x.bin"));
        assert_eq!(cue_file("FILE \"faixas/x.bin\" BINARY"), Some("faixas/x.bin"));
        assert_eq!(cue_file("FILE \"/etc/passwd\" BINARY"), None);
        assert_eq!(cue_file("FILE \"../../x.bin\" BINARY"), None);
        assert_eq!(cue_file("FILE \"a\\..\\..\\x.bin\" BINARY"), None);
        assert_eq!(cue_file("FILE \"C:\\x.bin\" BINARY"), None);
        assert_eq!(cue_file("FILE \"\" BINARY"), None);
        assert_eq!(cue_file("ﬁLE x.bin"), None);

        // read_cue com caminho absoluto não abre nada, mesmo que o arquivo exista
        let dir = std::env::temp_dir().join(format!("arkan-disc-abs-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let bin = dir.join("alvo.bin");
        std::fs::write(&bin, iso("BOOT2 = cdrom0:\\SLUS_209.46;1\n", 2048, 0)).unwrap();
        std::fs::write(dir.join("a.cue"), format!("FILE \"{}\" BINARY\n", bin.display())).unwrap();
        assert_eq!(read_cue(&dir.join("a.cue")), None);
        std::fs::write(dir.join("b.cue"), "FILE \"alvo.bin\" BINARY\n").unwrap();
        assert!(read_cue(&dir.join("b.cue")).is_some_and(|d| d.ps2));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn prefix_reader_cap() {
        let data: Vec<u8> = (0..10_000u32).map(|i| i as u8).collect();
        let mut p = Prefix::new(&data[..], 4096);
        let mut buf = [0u8; 16];
        p.seek(SeekFrom::Start(4000)).unwrap();
        p.read_exact(&mut buf).unwrap();
        assert_eq!(&buf[..], &data[4000..4016]);
        p.seek(SeekFrom::Start(4090)).unwrap();
        assert!(p.read_exact(&mut buf).is_err()); // passa do limite
        p.seek(SeekFrom::Start(0)).unwrap();
        p.read_exact(&mut buf).unwrap();
        assert_eq!(&buf[..], &data[..16]);
    }
}
