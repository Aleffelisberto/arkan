//! Cache local das capas (libretro-thumbnails).
//!
//! A interface pede `/api/cover?repo=…&kind=…&name=…`; o hub baixa do espelho no GitHub uma
//! vez e guarda em `<dados>/covers/`. Assim a biblioteca abre sem internet, não refaz
//! centenas de pedidos a cada início e não esbarra no limite do GitHub. Capas que não
//! existem ficam marcadas por um dia, para não perguntar de novo a cada tela.

use std::path::{Path, PathBuf};
use std::time::Duration;

/// Pastas de imagem aceitas (os nomes de `kind` em libretro-thumbnails).
const KINDS: [&str; 3] = ["Named_Boxarts", "Named_Snaps", "Named_Titles"];

/// Sistemas aceitos: os repositórios de libretro-thumbnails dos consoles do Arkan.
fn repo_ok(repo: &str) -> bool {
    repo.len() < 80 && repo.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
}

const MISSING_TTL: Duration = Duration::from_secs(24 * 3600);

/// Devolve a imagem (PNG) ou `None` se a capa não existe.
pub fn get(data: &Path, repo: &str, kind: &str, name: &str) -> Option<Vec<u8>> {
    if !repo_ok(repo) || !KINDS.contains(&kind) || name.is_empty() || name.len() > 300 {
        return None;
    }
    let file = cache_file(data, repo, kind, name);
    if let Ok(b) = std::fs::read(&file) {
        if is_png(&b) {
            return Some(b);
        }
        // cache de uma versão antiga do Arkan, que guardava o texto do symlink
        let _ = std::fs::remove_file(&file);
    }
    let missing = file.with_extension("missing");
    if std::fs::metadata(&missing).and_then(|m| m.modified()).is_ok_and(|t| t.elapsed().unwrap_or_default() < MISSING_TTL) {
        return None;
    }
    let agent = ureq::AgentBuilder::new().timeout_connect(Duration::from_secs(5)).timeout(Duration::from_secs(20)).build();
    let mut found = download(&agent, repo, kind, name)?;
    // Arquivo sem a região no nome ("Jogo.7z"): o repositório só tem "Jogo (USA) (En,Fr,Es)".
    // Procura na lista de arquivos da pasta um nome que comece igual.
    if found.is_none() && !name.contains(" (") {
        if let Some(full) = index(data, &agent, repo, kind).and_then(|names| best_match(&names, name)) {
            found = download(&agent, repo, kind, &full)?;
        }
    }
    match found {
        Some(buf) => {
            let _ = arkan_library::write_atomic(&file, &buf);
            Some(buf)
        }
        None => {
            let _ = arkan_library::write_atomic(&missing, b"");
            None
        }
    }
}

/// Baixa a imagem `name`. `Some(None)`: não existe; `None`: sem internet (não marca nada).
fn download(agent: &ureq::Agent, repo: &str, kind: &str, name: &str) -> Option<Option<Vec<u8>>> {
    // O libretro-thumbnails usa symlinks do git para capas iguais ("(USA) (Rev 2)" aponta
    // para "(USA)"), e o GitHub entrega o texto do link no lugar da imagem: segue o link.
    let mut target = name.to_string();
    for _ in 0..3 {
        let url = format!("https://raw.githubusercontent.com/libretro-thumbnails/{repo}/master/{kind}/{}.png", encode(&target));
        match agent.get(&url).call() {
            Ok(resp) => {
                let mut buf = Vec::new();
                use std::io::Read;
                resp.into_reader().take(8 * 1024 * 1024).read_to_end(&mut buf).ok()?;
                if is_png(&buf) {
                    return Some(Some(buf));
                }
                match symlink_target(&buf) {
                    Some(t) => target = t,
                    None => break,
                }
            }
            Err(ureq::Error::Status(404, _)) => break,
            // sem internet ou GitHub fora
            Err(_) => return None,
        }
    }
    Some(None)
}

const INDEX_TTL: Duration = Duration::from_secs(7 * 24 * 3600);

/// Nomes (sem ".png") das imagens de uma pasta do repositório. Vem da API do GitHub (duas
/// chamadas: a raiz e a pasta) e fica guardado uma semana em `covers/<repo>/<kind>/index.json`.
fn index(data: &Path, agent: &ureq::Agent, repo: &str, kind: &str) -> Option<Vec<String>> {
    let file = data.join("covers").join(repo).join(kind).join("index.json");
    let fresh = std::fs::metadata(&file).and_then(|m| m.modified()).is_ok_and(|t| t.elapsed().unwrap_or_default() < INDEX_TTL);
    if fresh {
        if let Some(v) = std::fs::read(&file).ok().and_then(|b| serde_json::from_slice(&b).ok()) {
            return Some(v);
        }
    }
    let tree = |sha: &str| -> Option<serde_json::Value> {
        let url = format!("https://api.github.com/repos/libretro-thumbnails/{repo}/git/trees/{sha}");
        let r = agent.get(&url).set("Accept", "application/vnd.github+json").set("User-Agent", "arkan").call().ok()?;
        serde_json::from_reader(r.into_reader().take(32 * 1024 * 1024)).ok()
    };
    use std::io::Read;
    let root = tree("master")?;
    let sha = root["tree"].as_array()?.iter().find(|t| t["path"] == kind)?["sha"].as_str()?.to_string();
    let dir = tree(&sha)?;
    let names: Vec<String> = dir["tree"]
        .as_array()?
        .iter()
        .filter_map(|t| t["path"].as_str()?.strip_suffix(".png").map(str::to_string))
        .collect();
    let _ = arkan_library::write_atomic(&file, serde_json::to_string(&names).ok()?.as_bytes());
    Some(names)
}

/// O nome do repositório para um jogo sem região: os que começam com "<nome> (", na ordem
/// EUA, mundo, Europa, Japão; entre iguais, o mais curto (o lançamento principal).
fn best_match(names: &[String], name: &str) -> Option<String> {
    let prefix = format!("{} (", name.to_lowercase());
    let rank = |n: &str| ["(usa", "(world", "(europe", "(japan"].iter().position(|r| n[prefix.len() - 1..].starts_with(r)).unwrap_or(9);
    names
        .iter()
        .filter(|n| n.to_lowercase().starts_with(&prefix))
        .min_by_key(|n| (rank(&n.to_lowercase()), n.len()))
        .cloned()
}

fn is_png(b: &[u8]) -> bool {
    b.starts_with(b"\x89PNG\r\n\x1a\n")
}

/// Nome da imagem para onde um symlink do repositório aponta (na mesma pasta), sem a
/// extensão. Só aceita um nome simples: nada de subir de pasta.
fn symlink_target(b: &[u8]) -> Option<String> {
    let t = std::str::from_utf8(b).ok()?.trim();
    let stem = t.strip_suffix(".png")?;
    (b.len() < 400 && !stem.is_empty() && !t.contains('/') && !t.contains('\\') && !t.contains('\n')).then(|| stem.to_string())
}

/// Nome de arquivo derivado de um hash: o nome do jogo nunca vira caminho no disco.
fn cache_file(data: &Path, repo: &str, kind: &str, name: &str) -> PathBuf {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    (repo, kind, name).hash(&mut h);
    let mut h2 = std::collections::hash_map::DefaultHasher::new();
    (name, kind, repo, 7u8).hash(&mut h2);
    data.join("covers").join(repo).join(kind).join(format!("{:016x}{:016x}.png", h.finish(), h2.finish()))
}

/// Percent-encoding de um segmento de URL.
fn encode(s: &str) -> String {
    let mut out = String::new();
    for b in s.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => out.push(b as char),
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

/// Decodifica um valor de query string (`+` vira espaço).
pub fn decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        match b[i] {
            b'+' => out.push(b' '),
            b'%' if i + 2 < b.len() => {
                match u8::from_str_radix(std::str::from_utf8(&b[i + 1..i + 3]).unwrap_or("zz"), 16) {
                    Ok(v) => {
                        out.push(v);
                        i += 2;
                    }
                    Err(_) => out.push(b'%'),
                }
            }
            c => out.push(c),
        }
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// Valor de um parâmetro da query string.
pub fn query_param(url: &str, key: &str) -> Option<String> {
    let q = url.split_once('?')?.1;
    q.split('&').find_map(|kv| {
        let (k, v) = kv.split_once('=').unwrap_or((kv, ""));
        (decode(k) == key).then(|| decode(v))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn follows_only_plain_symlinks() {
        assert_eq!(symlink_target(b"Legend of Zelda, The - Ocarina of Time (USA).png").as_deref(), Some("Legend of Zelda, The - Ocarina of Time (USA)"));
        assert_eq!(symlink_target(b"../../etc/x.png"), None);
        assert_eq!(symlink_target(b"sem extensao"), None);
        assert!(is_png(b"\x89PNG\r\n\x1a\nresto"));
        assert!(!is_png(b"Legend.png"));
    }

    #[test]
    fn region_less_name_finds_usa_first() {
        let names: Vec<String> = [
            "Prince of Persia - The Sands of Time (Europe) (En,Fr,De,Es,It)",
            "Prince of Persia - The Sands of Time (Korea) (En,Ko)",
            "Prince of Persia - The Sands of Time (USA) (En,Fr,Es)",
            "Prince of Persia - Warrior Within (USA)",
        ]
        .map(String::from)
        .to_vec();
        assert_eq!(best_match(&names, "Prince of Persia - The Sands of Time").as_deref(), Some("Prince of Persia - The Sands of Time (USA) (En,Fr,Es)"));
        assert_eq!(best_match(&names, "Prince of Persia - Warrior"), None);
    }

    #[test]
    fn query() {
        let u = "/api/cover?repo=Sony_-_PlayStation_2&kind=Named_Boxarts&name=God%20of%20War%20(USA)%20%26%20x";
        assert_eq!(query_param(u, "name").as_deref(), Some("God of War (USA) & x"));
        assert_eq!(query_param(u, "repo").as_deref(), Some("Sony_-_PlayStation_2"));
        assert_eq!(decode("a%2"), "a%2");
        assert_eq!(encode("God of War (USA)"), "God%20of%20War%20%28USA%29");
    }

    #[test]
    fn rejects_bad_input() {
        let d = std::env::temp_dir();
        assert!(get(&d, "../etc", "Named_Boxarts", "x").is_none());
        assert!(get(&d, "Sony_-_PlayStation", "../../x", "x").is_none());
        let f = cache_file(&d, "R", "Named_Boxarts", "../../../etc/passwd");
        assert!(f.starts_with(d.join("covers/R/Named_Boxarts")));
    }
}
