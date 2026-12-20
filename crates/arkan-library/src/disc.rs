//! Olha dentro de discos de PlayStation para saber se são de PS1 ou PS2.
//!
//! Os dois usam os mesmos formatos (.cue/.bin, .chd e, no PS2, .iso). O `SYSTEM.CNF`
//! na raiz do disco resolve: `BOOT2 = cdrom0:\SLUS_209.46;1` é PS2 e
//! `BOOT = cdrom:\SCUS_944.26;1` é PS1. O código do jogo (SLUS-20946) vira o id.
//!
//! No .chd os dados vêm comprimidos; ali só os metadados dizem se é DVD (sempre PS2)
//! ou CD (quase sempre PS1).

use std::fs::File;
use std::io::{self, Read, Seek, SeekFrom};
use std::path::{Component, Path};

#[derive(Debug, PartialEq, Eq)]
pub struct Disc {
    pub ps2: bool,
    /// Código do jogo, ex.: "SLUS-20946".
    pub serial: Option<String>,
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

    /// Conteúdo de um arquivo na raiz do disco (até 4 KB, o bastante para o SYSTEM.CNF).
    /// O disco vem do usuário: qualquer campo pode estar corrompido, nada aqui pode dar panic.
    fn root_file(&mut self, want: &str) -> Option<Vec<u8>> {
        let pvd = self.read(16)?;
        let root = &pvd[156..190];
        let lba = u32::from_le_bytes(root[2..6].try_into().ok()?);
        let len = u32::from_le_bytes(root[10..14].try_into().ok()?);
        for n in 0..len.div_ceil(2048).min(16) {
            let sec = self.read(lba.checked_add(n)?)?;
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
                        let flba = u32::from_le_bytes(rec[2..6].try_into().ok()?);
                        let flen = (u32::from_le_bytes(rec[10..14].try_into().ok()?) as usize).min(4096);
                        let mut out = Vec::with_capacity(flen);
                        for k in 0..flen.div_ceil(2048) as u32 {
                            out.extend_from_slice(&self.read(flba.checked_add(k)?)?);
                        }
                        out.truncate(flen);
                        return Some(out);
                    }
                }
                i += rec_len;
            }
        }
        None
    }
}

/// Lê o SYSTEM.CNF de uma imagem, tentando os formatos de setor comuns
/// (2048 puro, 2352 em Mode 2 e em Mode 1).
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
    /// jogo de um console que o Arkan não tem (nome para mostrar)
    Other(&'static str),
    /// disco que dá para ler, mas não é jogo (instalador, filmes, arquivos)
    NotGame,
    /// não deu para ler como disco: fica com o que a extensão diz
    Unknown,
}

/// Olha o disco: cabeçalho de GameCube/Wii, ISO 9660 nos três formatos de setor comuns
/// (2048 puro, 2352 em Mode 2 e em Mode 1) e, dentro dele, o que tem na raiz.
pub fn kind<R: Read + Seek>(r: R) -> Kind {
    let mut r = Some(r);
    // GameCube e Wii não usam ISO 9660: o número mágico fica no cabeçalho
    if let Some(f) = r.as_mut() {
        let mut h = [0u8; 0x20];
        if f.seek(SeekFrom::Start(0)).is_ok() && f.read_exact(&mut h).is_ok() {
            if h[0x1C..0x20] == [0xC2, 0x33, 0x9F, 0x3D] {
                return Kind::Other("GameCube");
            }
            if h[0x18..0x1C] == [0x5D, 0x1C, 0x9E, 0xA3] {
                return Kind::Other("Wii");
            }
        }
    }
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
            if img.root_file("UMD_DATA.BIN").is_some() || img.root_file("PSP_GAME").is_some() {
                return Kind::Other("PSP");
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
