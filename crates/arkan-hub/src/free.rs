//! Jogos livres: homebrew que os próprios autores distribuem de graça, para quem está no hub
//! e quer algo novo. O catálogo (`catalog/jogos-livres.toml`) fica no repositório: o hub lê a
//! versão do GitHub (assim a lista cresce sem precisar de versão nova do Arkan) e, sem
//! internet, a cópia embutida. O arquivo vem do endereço do autor, nunca de um espelho do
//! Arkan, e só entra na biblioteca se o SHA-256 bater com o do catálogo.

use anyhow::{bail, Context, Result};
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::io::Read as _;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, Instant};

const EMBEDDED: &str = include_str!("../../../catalog/jogos-livres.toml");
const REMOTE: &str = "https://raw.githubusercontent.com/Aleffelisberto/arkan/main/catalog/jogos-livres.toml";
/// Nenhum homebrew do catálogo chega perto; é só um teto contra um link trocado.
const MAX_BYTES: u64 = 768 * 1024 * 1024;

#[derive(Deserialize, Clone, Debug)]
pub struct Entry {
    pub id: String,
    pub title: String,
    /// snes, n64, gba, ps1 ou ps2
    pub console: String,
    pub author: String,
    pub year: u32,
    pub license: String,
    /// página do jogo, do autor
    pub page: String,
    /// download direto do arquivo (ROM ou zip com ela)
    pub url: String,
    pub sha256: String,
    pub size: u64,
    /// dentro do zip, a ROM; vazio quando o download já é a ROM
    #[serde(default)]
    pub file_in_zip: String,
    pub desc: String,
}

#[derive(Deserialize)]
struct Catalog {
    jogo: Vec<Entry>,
}

fn parse(s: &str) -> Result<Vec<Entry>> {
    let c: Catalog = toml::from_str(s)?;
    Ok(c.jogo.into_iter().filter(|e| e.id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-') && !e.id.is_empty()).collect())
}

/// Catálogo e se veio da internet. A versão do GitHub fica guardada por uma hora.
pub fn catalog() -> (Vec<Entry>, bool) {
    static CACHE: Mutex<Option<(Instant, Vec<Entry>, bool)>> = Mutex::new(None);
    let mut g = CACHE.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((at, list, online)) = g.as_ref() {
        // sem internet, tenta de novo logo: a pessoa pode ter acabado de conectar
        let ttl = if *online { 3600 } else { 30 };
        if at.elapsed() < Duration::from_secs(ttl) {
            return (list.clone(), *online);
        }
    }
    let agent = ureq::AgentBuilder::new().timeout(Duration::from_secs(5)).build();
    let embedded = || parse(EMBEDDED).unwrap_or_default();
    // qualquer resposta do GitHub (até um 404) quer dizer que há internet
    let (list, online) = match agent.get(REMOTE).call() {
        Ok(r) => (r.into_string().ok().and_then(|s| parse(&s).ok()).unwrap_or_else(embedded), true),
        Err(ureq::Error::Status(..)) => (embedded(), true),
        Err(_) => (embedded(), false),
    };
    *g = Some((Instant::now(), list.clone(), online));
    (list, online)
}

/// Pasta dos jogos livres, dentro da pasta de dados (entra na biblioteca como qualquer outra).
pub fn dir(data: &Path) -> PathBuf {
    data.join("jogos-livres")
}

/// Onde a ROM de um jogo fica depois de baixada: `<título>.<extensão>`, para a biblioteca
/// mostrar o nome certo (homebrew não está nas listas de jogos conhecidos).
pub fn dest(data: &Path, e: &Entry) -> PathBuf {
    let inner = if e.file_in_zip.is_empty() { e.url.rsplit('/').next().unwrap_or("") } else { e.file_in_zip.rsplit('/').next().unwrap_or("") };
    let ext = Path::new(inner).extension().and_then(|x| x.to_str()).unwrap_or("bin").to_lowercase();
    let name: String = e.title.chars().map(|c| if r#"\/:*?"<>|"#.contains(c) { ' ' } else { c }).collect();
    dir(data).join(format!("{}.{ext}", name.trim()))
}

/// Andamento de um download: bytes recebidos, total e o erro, se deu errado.
#[derive(Clone, Default)]
pub struct Job {
    pub got: u64,
    pub total: u64,
    pub error: Option<String>,
    pub done: bool,
}

static JOBS: Mutex<Option<HashMap<String, Job>>> = Mutex::new(None);

fn jobs<R>(f: impl FnOnce(&mut HashMap<String, Job>) -> R) -> R {
    let mut g = JOBS.lock().unwrap_or_else(|e| e.into_inner());
    f(g.get_or_insert_with(HashMap::new))
}

pub fn job(id: &str) -> Option<Job> {
    jobs(|j| j.get(id).cloned())
}

/// Baixa numa thread; `then` roda ao terminar bem (pôr a pasta na biblioteca e reescanear).
/// Um download por jogo: pedir de novo enquanto baixa não faz nada.
pub fn start(data: PathBuf, e: Entry, then: impl FnOnce() + Send + 'static) {
    let busy = jobs(|j| {
        if j.get(&e.id).is_some_and(|x| !x.done && x.error.is_none()) {
            return true;
        }
        j.insert(e.id.clone(), Job { total: e.size, ..Job::default() });
        false
    });
    if busy {
        return;
    }
    std::thread::spawn(move || {
        let id = e.id.clone();
        match fetch(&data, &e) {
            Ok(()) => {
                jobs(|j| j.entry(id).or_default().done = true);
                then();
            }
            Err(err) => {
                eprintln!("jogo livre {}: {err:#}", e.id);
                jobs(|j| j.entry(id).or_default().error = Some(format!("{err:#}")));
            }
        }
    });
}

fn fetch(data: &Path, e: &Entry) -> Result<()> {
    let agent = ureq::AgentBuilder::new().timeout_connect(Duration::from_secs(15)).timeout_read(Duration::from_secs(60)).build();
    let r = agent.get(&e.url).call().context("não deu para baixar (sem internet, ou o site do autor não respondeu)")?;
    let mut body = Vec::with_capacity(e.size as usize);
    let mut rd = r.into_reader().take(MAX_BYTES);
    let mut buf = [0u8; 64 * 1024];
    loop {
        let n = rd.read(&mut buf)?;
        if n == 0 {
            break;
        }
        body.extend_from_slice(&buf[..n]);
        let got = body.len() as u64;
        jobs(|j| j.entry(e.id.clone()).or_default().got = got);
    }
    let hash = hex(&Sha256::digest(&body));
    if !hash.eq_ignore_ascii_case(e.sha256.trim()) {
        bail!("o arquivo do autor mudou desde que o Arkan conferiu; o jogo não foi instalado");
    }
    let bytes = if e.file_in_zip.is_empty() {
        body
    } else {
        let mut z = zip::ZipArchive::new(std::io::Cursor::new(body))?;
        let mut f = z.by_name(&e.file_in_zip).context("o pacote não tem o arquivo esperado")?;
        let mut out = Vec::new();
        f.read_to_end(&mut out)?;
        out
    };
    let dest = dest(data, e);
    std::fs::create_dir_all(dir(data))?;
    arkan_library::write_atomic(&dest, &bytes)?;
    Ok(())
}

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn embedded_catalog_parses() {
        let list = parse(EMBEDDED).expect("catálogo embutido inválido");
        for e in &list {
            assert!(["snes", "n64", "gba", "ps1", "ps2"].contains(&e.console.as_str()), "{}: console {}", e.id, e.console);
            assert_eq!(e.sha256.len(), 64, "{}: sha256", e.id);
            assert!(e.url.starts_with("https://"), "{}: url", e.id);
        }
    }

    #[test]
    fn dest_uses_title_and_rom_extension() {
        let e = Entry {
            id: "x".into(),
            title: "Jogo: Teste/2".into(),
            console: "gba".into(),
            author: String::new(),
            year: 2020,
            license: String::new(),
            page: String::new(),
            url: "https://exemplo.org/jogo.zip".into(),
            sha256: String::new(),
            size: 0,
            file_in_zip: "pasta/Jogo.GBA".into(),
            desc: String::new(),
        };
        assert_eq!(dest(Path::new("/d"), &e), Path::new("/d/jogos-livres/Jogo  Teste 2.gba"));
    }
}
