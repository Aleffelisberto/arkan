//! Sincronização de saves por pasta (Syncthing, Dropbox, Google Drive desktop...).
//!
//! Sem servidor: o Arkan copia os saves para uma pasta que o usuário escolhe, e o programa
//! de sincronização dele leva essa pasta para os outros computadores. Nos dois sentidos,
//! o arquivo mais novo ganha. O que seria sobrescrito no computador vai antes para
//! `<dados>/sync-backup/<data>/`, então um relógio errado não apaga um save.
//!
//! Roda ao abrir o hub, antes de abrir um jogo (traz os saves de outro computador) e
//! depois de fechar (leva os novos). Nunca com um jogo aberto: o runtime grava os saves.

use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

/// Pastas sincronizadas: (dentro dos dados do Arkan, dentro da pasta de sync, pasta de
/// dentro que fica de fora). Do PSP vão só os saves do memory stick (`saves/PSP/SAVEDATA`,
/// uma pasta por jogo); o resto de `saves/PSP` é cache de shaders e estados internos do
/// PPSSPP, que não servem em outro computador.
const PAIRS: [(&str, &str, Option<&str>); 3] = [
    ("saves", "saves", Some("PSP")),
    ("saves/PSP/SAVEDATA", "psp-savedata", None),
    ("system/pcsx2/memcards", "ps2-memcards", None),
];

/// Diferença de horário abaixo da qual dois arquivos contam como iguais
/// (sistemas de arquivos e programas de sync arredondam a data).
const SLACK: Duration = Duration::from_secs(2);

#[derive(Debug, Default, Clone, serde::Serialize)]
pub struct Report {
    /// Arquivos trazidos da pasta de sync para este computador.
    pub pulled: usize,
    /// Arquivos levados deste computador para a pasta de sync.
    pub pushed: usize,
}

pub fn run(data: &Path, sync_dir: &Path) -> std::io::Result<Report> {
    if !sync_dir.is_dir() {
        return Err(std::io::Error::new(std::io::ErrorKind::NotFound, format!("a pasta {} não existe", sync_dir.display())));
    }
    let mut report = Report::default();
    let stamp = humantime_stamp();
    for (local, remote, skip) in PAIRS {
        let local = data.join(local);
        let remote = sync_dir.join("arkan").join(remote);
        let mut rels = files(&local, skip);
        rels.extend(files(&remote, skip));
        rels.sort();
        rels.dedup();
        for rel in rels {
            let (l, r) = (local.join(&rel), remote.join(&rel));
            match (mtime(&l), mtime(&r)) {
                (Some(lt), Some(rt)) if newer(rt, lt) => {
                    backup(data, &stamp, &rel, &l)?;
                    copy(&r, &l, rt)?;
                    report.pulled += 1;
                }
                (Some(lt), Some(rt)) if newer(lt, rt) => {
                    copy(&l, &r, lt)?;
                    report.pushed += 1;
                }
                (Some(lt), None) => {
                    copy(&l, &r, lt)?;
                    report.pushed += 1;
                }
                (None, Some(rt)) => {
                    copy(&r, &l, rt)?;
                    report.pulled += 1;
                }
                _ => {}
            }
        }
    }
    Ok(report)
}

fn newer(a: SystemTime, b: SystemTime) -> bool {
    a.duration_since(b).is_ok_and(|d| d > SLACK)
}

fn mtime(p: &Path) -> Option<SystemTime> {
    let m = std::fs::metadata(p).ok()?;
    m.is_file().then(|| m.modified().ok()).flatten()
}

/// Caminhos relativos dos arquivos (até 3 níveis), sem temporários nem ocultos, e sem a
/// pasta `skip` da raiz.
fn files(root: &Path, skip: Option<&str>) -> Vec<PathBuf> {
    fn walk(root: &Path, dir: &Path, depth: u32, skip: Option<&str>, out: &mut Vec<PathBuf>) {
        let Ok(rd) = std::fs::read_dir(dir) else { return };
        for e in rd.flatten() {
            let name = e.file_name().to_string_lossy().into_owned();
            if name.starts_with('.') || name.ends_with(".tmp") || name.ends_with(".part") || name.ends_with(".ppm") {
                continue;
            }
            let Ok(ft) = e.file_type() else { continue };
            if ft.is_dir() && depth == 0 && skip == Some(name.as_str()) {
                continue;
            }
            if ft.is_dir() && depth < 3 {
                walk(root, &e.path(), depth + 1, skip, out);
            } else if ft.is_file() {
                if let Ok(rel) = e.path().strip_prefix(root) {
                    out.push(rel.to_path_buf());
                }
            }
        }
    }
    let mut out = vec![];
    walk(root, root, 0, skip, &mut out);
    out
}

/// Cópia atômica que preserva a data (é ela que decide quem é mais novo na próxima vez).
fn copy(from: &Path, to: &Path, when: SystemTime) -> std::io::Result<()> {
    let bytes = std::fs::read(from)?;
    arkan_library::write_atomic(to, &bytes)?;
    std::fs::File::options().write(true).open(to)?.set_modified(when)
}

fn backup(data: &Path, stamp: &str, rel: &Path, file: &Path) -> std::io::Result<()> {
    let dest = data.join("sync-backup").join(stamp).join(rel);
    if let Some(d) = dest.parent() {
        std::fs::create_dir_all(d)?;
    }
    std::fs::copy(file, dest).map(|_| ())
}

/// "2026-12-19_0312" (UTC), sem depender de crate de datas.
fn humantime_stamp() -> String {
    let secs = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
    let days = secs / 86400;
    let (h, m) = ((secs % 86400) / 3600, (secs % 3600) / 60);
    // dias desde 1970 → data (algoritmo de Howard Hinnant)
    let z = days as i64 + 719468;
    let era = z.div_euclid(146097);
    let doe = z - era * 146097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let mo = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + if mo <= 2 { 1 } else { 0 };
    format!("{y:04}-{mo:02}-{d:02}_{h:02}{m:02}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn newest_wins_both_ways_and_backs_up() {
        let root = std::env::temp_dir().join(format!("arkan-sync-{}", std::process::id()));
        let (data, sync) = (root.join("data"), root.join("sync"));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(data.join("saves")).unwrap();
        std::fs::create_dir_all(&sync).unwrap();
        let old = SystemTime::now() - Duration::from_secs(3600);
        let set = |p: &Path, t| std::fs::File::options().write(true).open(p).unwrap().set_modified(t).unwrap();

        // só aqui: vai para a pasta de sync
        std::fs::write(data.join("saves/a.srm"), b"local").unwrap();
        // nos dois, o da pasta de sync é mais novo: vem para cá, e o daqui vai para o backup
        std::fs::write(data.join("saves/b.srm"), b"velho").unwrap();
        set(&data.join("saves/b.srm"), old);
        std::fs::create_dir_all(sync.join("arkan/saves")).unwrap();
        std::fs::write(sync.join("arkan/saves/b.srm"), b"novo").unwrap();

        let r = run(&data, &sync).unwrap();
        assert_eq!((r.pulled, r.pushed), (1, 1));
        assert_eq!(std::fs::read(sync.join("arkan/saves/a.srm")).unwrap(), b"local");
        assert_eq!(std::fs::read(data.join("saves/b.srm")).unwrap(), b"novo");
        let backups: Vec<_> = std::fs::read_dir(data.join("sync-backup")).unwrap().flatten().collect();
        assert_eq!(std::fs::read(backups[0].path().join("b.srm")).unwrap(), b"velho");

        // segunda vez: nada muda
        let r = run(&data, &sync).unwrap();
        assert_eq!((r.pulled, r.pushed), (0, 0));
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn psp_memory_stick_only() {
        let root = std::env::temp_dir().join(format!("arkan-sync-psp-{}", std::process::id()));
        let (data, sync) = (root.join("data"), root.join("sync"));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(data.join("saves/PSP/SAVEDATA/ULUS10041DATA")).unwrap();
        std::fs::create_dir_all(data.join("saves/PSP/SYSTEM/CACHE")).unwrap();
        std::fs::create_dir_all(&sync).unwrap();
        std::fs::write(data.join("saves/PSP/SAVEDATA/ULUS10041DATA/DATA.BIN"), b"save").unwrap();
        std::fs::write(data.join("saves/PSP/SAVEDATA/ULUS10041DATA/PARAM.SFO"), b"sfo").unwrap();
        std::fs::write(data.join("saves/PSP/SYSTEM/CACHE/x.vkshadercache"), b"cache").unwrap();
        let r = run(&data, &sync).unwrap();
        assert_eq!(r.pushed, 2);
        assert_eq!(std::fs::read(sync.join("arkan/psp-savedata/ULUS10041DATA/DATA.BIN")).unwrap(), b"save");
        assert!(!sync.join("arkan/saves/PSP").exists());
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn stamp_format() {
        assert_eq!(humantime_stamp().len(), "2026-12-19_0312".len());
    }
}
