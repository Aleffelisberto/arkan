//! Conquistas sem internet.
//!
//! A rcheevos precisa do servidor para três coisas antes de acompanhar um jogo:
//! login (`login2`), a lista de conquistas (`achievementsets`) e a sessão com as
//! já desbloqueadas (`startsession`). Com internet, o Arkan guarda as duas últimas
//! em `<dados>/cheevos/offline/`; sem internet, responde com a cópia guardada e o
//! login é montado a partir da conta gravada (sem guardar o token de novo).
//!
//! Conquistas feitas sem internet vão para `pending.json` e a rcheevos recebe um
//! "sucesso" local. Quando a internet volta (no jogo ou no hub), cada uma é
//! enviada com `o` = segundos desde o desbloqueio, que o servidor aceita como
//! desbloqueio atrasado (a assinatura `v` inclui esse valor).

use crate::{agent, ffi, Account};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::ffi::{c_char, CString};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

/// `ARKAN_RA_OFFLINE=1` simula a falta de internet (para testar sem desligar a rede).
pub(crate) fn simulated() -> bool {
    std::env::var_os("ARKAN_RA_OFFLINE").is_some_and(|v| v == "1")
}

pub(crate) fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

pub(crate) fn dir(data: &Path) -> PathBuf {
    data.join("cheevos").join("offline")
}

/// Uma conquista feita sem internet, à espera de ser enviada.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Pending {
    pub user: String,
    pub achievement: u32,
    #[serde(default)]
    pub hardcore: bool,
    /// Hash do jogo (o servidor usa para saber qual versão foi jogada).
    #[serde(default)]
    pub hash: String,
    #[serde(default)]
    pub game: u32,
    /// Segundos desde 1970 em que a conquista foi feita.
    pub when: u64,
}

fn pending_path(data: &Path) -> PathBuf {
    dir(data).join("pending.json")
}

pub fn load_pending(data: &Path) -> Vec<Pending> {
    std::fs::read(pending_path(data)).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
}

fn save_pending(data: &Path, list: &[Pending]) -> std::io::Result<()> {
    if list.is_empty() {
        return match std::fs::remove_file(pending_path(data)) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e),
            _ => Ok(()),
        };
    }
    write_atomic(&pending_path(data), &serde_json::to_vec_pretty(list).expect("serializa"))
}

fn write_atomic(p: &Path, bytes: &[u8]) -> std::io::Result<()> {
    if let Some(parent) = p.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let tmp = p.with_extension("tmp");
    std::fs::write(&tmp, bytes)?;
    std::fs::rename(&tmp, p)
}

/// Guarda uma conquista para enviar depois (sem repetir a mesma).
pub(crate) fn queue(data: &Path, p: Pending) -> std::io::Result<()> {
    let mut list = load_pending(data);
    if list.iter().any(|x| x.user == p.user && x.achievement == p.achievement && x.hardcore == p.hardcore) {
        return Ok(());
    }
    list.push(p);
    save_pending(data, &list)
}

/// Parâmetros `chave=valor` de uma requisição (corpo do POST ou query da URL).
pub(crate) fn params(url: &str, post: Option<&str>) -> HashMap<String, String> {
    let q = post.unwrap_or_else(|| url.split_once('?').map(|(_, q)| q).unwrap_or(""));
    q.split('&')
        .filter_map(|kv| kv.split_once('='))
        .map(|(k, v)| (decode(k), decode(v)))
        .collect()
}

fn decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        match b[i] {
            b'+' => out.push(b' '),
            b'%' if i + 2 < b.len() => {
                match std::str::from_utf8(&b[i + 1..i + 3]).ok().and_then(|h| u8::from_str_radix(h, 16).ok()).ok_or(()) {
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

/// Nome do arquivo de cache de uma requisição, se ela é das que valem guardar.
pub(crate) fn cache_key(p: &HashMap<String, String>) -> Option<String> {
    let safe = |s: &str| s.chars().all(|c| c.is_ascii_alphanumeric()) && !s.is_empty();
    match p.get("r")?.as_str() {
        "achievementsets" => match p.get("m") {
            Some(m) if safe(m) => Some(format!("sets-{m}")),
            _ => p.get("g").filter(|g| safe(g)).map(|g| format!("sets-g{g}")),
        },
        "startsession" => p.get("g").filter(|g| safe(g)).map(|g| format!("session-{g}")),
        _ => None,
    }
}

pub(crate) fn cache_load(data: &Path, key: &str) -> Option<String> {
    std::fs::read_to_string(dir(data).join(format!("{key}.json"))).ok()
}

pub(crate) fn cache_store(data: &Path, key: &str, body: &str) {
    if let Err(e) = write_atomic(&dir(data).join(format!("{key}.json")), body.as_bytes()) {
        eprintln!("RetroAchievements: não deu para guardar a cópia offline: {e}");
    }
}

/// Resposta do servidor com `"Success": true`.
pub(crate) fn succeeded(body: &str) -> bool {
    serde_json::from_str::<serde_json::Value>(body).is_ok_and(|v| v["Success"].as_bool() == Some(true))
}

/// Sessão guardada com a hora atual do "servidor" (a rcheevos usa para as datas).
pub(crate) fn session_now(body: &str) -> String {
    let Ok(mut v) = serde_json::from_str::<serde_json::Value>(body) else { return body.to_string() };
    v["ServerNow"] = now().into();
    v.to_string()
}

/// Marca a conquista como desbloqueada na sessão guardada do jogo: assim, numa
/// próxima vez sem internet, ela não dispara de novo.
pub(crate) fn mark_unlocked(data: &Path, game: u32, achievement: u32, hardcore: bool, when: u64) {
    if game == 0 {
        return;
    }
    let key = format!("session-{game}");
    let Some(body) = cache_load(data, &key) else { return };
    let Ok(mut v) = serde_json::from_str::<serde_json::Value>(&body) else { return };
    let field = if hardcore { "HardcoreUnlocks" } else { "Unlocks" };
    if !v[field].is_array() {
        v[field] = serde_json::Value::Array(Vec::new());
    }
    let list = v[field].as_array_mut().expect("é array");
    if !list.iter().any(|u| u["ID"].as_u64() == Some(achievement as u64)) {
        list.push(serde_json::json!({"ID": achievement, "When": when}));
        cache_store(data, &key, &v.to_string());
    }
}

/// Login montado da conta gravada, para a rcheevos seguir sem o servidor.
pub(crate) fn login_body(account: &Account) -> String {
    serde_json::json!({
        "Success": true,
        "User": account.username,
        "Token": account.token,
        "Score": account.score,
        "SoftcoreScore": account.score,
        "Messages": 0,
    })
    .to_string()
}

/// "Sucesso" local de uma conquista guardada para depois.
pub(crate) fn award_body(achievement: u32, score: u32) -> String {
    serde_json::json!({"Success": true, "AchievementID": achievement, "Score": score, "SoftcoreScore": score}).to_string()
}

/// Requisição de desbloqueio atrasado, assinada pela rcheevos.
fn award_request(account: &Account, p: &Pending) -> Result<(String, String), String> {
    let user = CString::new(account.username.as_str()).map_err(|_| "conta inválida")?;
    let token = CString::new(account.token.as_str()).map_err(|_| "conta inválida")?;
    let hash = CString::new(p.hash.as_str()).map_err(|_| "hash inválido")?;
    let seconds = now().saturating_sub(p.when).min(u32::MAX as u64) as u32;
    let mut url = vec![0 as c_char; 256];
    let mut post = vec![0 as c_char; 512];
    let r = unsafe {
        ffi::arkan_rc_award_request(
            user.as_ptr(),
            token.as_ptr(),
            p.achievement,
            p.hardcore as u32,
            hash.as_ptr(),
            seconds,
            url.as_mut_ptr(),
            url.len(),
            post.as_mut_ptr(),
            post.len(),
        )
    };
    if r != ffi::RC_OK {
        return Err(format!("não deu para montar o envio ({r})"));
    }
    Ok((crate::cstr(url.as_ptr()), crate::cstr(post.as_ptr())))
}

/// Resultado de [`flush_pending`].
#[derive(Debug, Default, PartialEq)]
pub struct Flushed {
    /// Aceitas pelo servidor (ou que ele já tinha).
    pub sent: usize,
    /// Recusadas de vez pelo servidor (ex.: conquista apagada); saem da fila.
    pub dropped: usize,
    /// Ainda na fila (sem internet ou servidor fora do ar).
    pub left: usize,
}

/// Envia as conquistas feitas sem internet. Para no primeiro erro de rede.
pub fn flush_pending(data: &Path, account: &Account, user_agent: &str) -> Flushed {
    let mut list = load_pending(data);
    let mut out = Flushed::default();
    let mut keep = Vec::new();
    let mut offline = false;
    for p in list.drain(..) {
        // outra conta: fica guardada para quando ela voltar
        if offline || p.user != account.username {
            keep.push(p);
            continue;
        }
        let (url, post) = match award_request(account, &p) {
            Ok(x) => x,
            Err(e) => {
                eprintln!("RetroAchievements: conquista {} descartada: {e}", p.achievement);
                out.dropped += 1;
                continue;
            }
        };
        if simulated() {
            offline = true;
            keep.push(p);
            continue;
        }
        let res = agent()
            .post(&url)
            .set("User-Agent", user_agent)
            .set("Content-Type", "application/x-www-form-urlencoded")
            .send_string(&post);
        match res {
            Ok(r) => {
                let body = r.into_string().unwrap_or_default();
                if succeeded(&body) {
                    out.sent += 1;
                } else {
                    eprintln!("RetroAchievements: conquista {} recusada: {body}", p.achievement);
                    out.dropped += 1;
                }
            }
            // 4xx: o servidor recusou de vez; 5xx ou rede: tenta de novo depois
            Err(ureq::Error::Status(code, r)) if code < 500 => {
                eprintln!("RetroAchievements: conquista {} recusada ({code}): {}", p.achievement, r.into_string().unwrap_or_default());
                out.dropped += 1;
            }
            Err(_) => {
                offline = true;
                keep.push(p);
            }
        }
    }
    out.left = keep.iter().filter(|p| p.user == account.username).count();
    if let Err(e) = save_pending(data, &keep) {
        eprintln!("RetroAchievements: não deu para gravar a fila offline: {e}");
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("arkan-offline-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        d
    }

    #[test]
    fn params_and_keys() {
        let p = params("https://retroachievements.org/dorequest.php", Some("r=achievementsets&u=fulano&t=abc&m=0123abcd"));
        assert_eq!(p["r"], "achievementsets");
        assert_eq!(cache_key(&p).as_deref(), Some("sets-0123abcd"));
        let p = params("https://x/dorequest.php", Some("r=startsession&u=a&t=b&g=11359&h=0&m=ff&l=12.5"));
        assert_eq!(cache_key(&p).as_deref(), Some("session-11359"));
        let p = params("https://x/dorequest.php?r=ping&g=1", None);
        assert_eq!(p["r"], "ping");
        assert_eq!(cache_key(&p), None);
        // nada de caminhos estranhos no nome do arquivo
        let p = params("https://x", Some("r=startsession&g=..%2Fx"));
        assert_eq!(cache_key(&p), None);
        assert_eq!(decode("a%20b+c%2"), "a b c%2");
    }

    #[test]
    fn queue_dedupes_and_session_gets_unlock() {
        let data = tmp("queue");
        let p = Pending { user: "u".into(), achievement: 7, hardcore: false, hash: "h".into(), game: 3, when: 100 };
        queue(&data, p.clone()).unwrap();
        queue(&data, p.clone()).unwrap();
        assert_eq!(load_pending(&data), vec![p]);

        cache_store(&data, "session-3", r#"{"Success":true,"Unlocks":[{"ID":1,"When":5}],"ServerNow":5}"#);
        mark_unlocked(&data, 3, 7, false, 100);
        mark_unlocked(&data, 3, 7, false, 100);
        let v: serde_json::Value = serde_json::from_str(&cache_load(&data, "session-3").unwrap()).unwrap();
        assert_eq!(v["Unlocks"].as_array().unwrap().len(), 2);
        assert!(session_now(&cache_load(&data, "session-3").unwrap()).contains("ServerNow"));
        save_pending(&data, &[]).unwrap();
        assert!(load_pending(&data).is_empty());
        let _ = std::fs::remove_dir_all(&data);
    }

    #[test]
    fn award_request_is_signed() {
        let acc = Account { username: "fulano".into(), token: "tok".into(), score: 0 };
        let p = Pending { user: "fulano".into(), achievement: 42, hardcore: false, hash: "abcd".into(), game: 1, when: now() - 90 };
        let (url, post) = award_request(&acc, &p).unwrap();
        assert!(url.contains("dorequest.php"));
        let q = params(&url, Some(&post));
        assert_eq!(q["r"], "awardachievement");
        assert_eq!(q["a"], "42");
        assert_eq!(q["m"], "abcd");
        assert!(q["o"].parse::<u32>().unwrap() >= 90);
        assert_eq!(q["v"].len(), 32);
    }
}
