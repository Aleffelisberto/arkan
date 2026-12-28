//! Menu do Arkan durante o jogo: painel lateral que pausa o jogo (como no protótipo).

use crate::overlay::{Canvas, Fonts, Rgba, Weight, BLACK, DIM, RED, WHITE};
use arkan_library::battery::{Battery, Pad, LOW};
use arkan_cheevos::GameProgress;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Action {
    Resume,
    Save,
    Load,
    Reset,
    Scanlines,
    Fullscreen,
    /// consoles 3D: bicúbico nítido ou pixel cru
    Sharp,
    /// SNES e GBA: pixel cru, suave, TV de tubo ou tela LCD
    Filter,
    /// GBA: cores da tela do aparelho ou cruas
    GbaColor,
    /// consoles 3D: FXAA e realce de cor
    PostFx,
    /// PS2: filtro anisotrópico e blending de precisão alta
    Ps2Quality,
    /// PS2: mostra ou pula a abertura da BIOS (vale ao abrir o jogo de novo)
    Ps2Intro,
    /// liga/desliga a vibração do controle
    Rumble,
    /// volume só do jogo (◀ ▶ ou A)
    Volume,
    /// volume do computador, o da barra do sistema (◀ ▶ ou A)
    SysVolume,
    /// PS2: troca a resolução interna (reabre o jogo no mesmo ponto)
    Resolution,
    /// PS2: liga/desliga o patch de widescreen (reabre o jogo no mesmo ponto)
    Widescreen,
    /// lista de conquistas do RetroAchievements deste jogo
    Cheevos,
    /// troca os jogadores entre os controles (com mais de um controle ligado)
    Players,
    /// lista de atalhos do controle e do teclado
    Shortcuts,
    /// liga/desliga o ajuste de compatibilidade da lista do Arkan (reabre o jogo no mesmo ponto)
    Compat,
    Quit,
}

pub struct Item {
    pub action: Action,
    pub label: &'static str,
    pub value: String,
    pub enabled: bool,
    /// explicação mostrada embaixo do menu quando o item está selecionado
    pub note: Option<String>,
}

pub struct Menu {
    pub open: bool,
    pub sel: usize,
}

impl Menu {
    pub fn new() -> Self {
        Self { open: false, sel: 0 }
    }

    /// Move a seleção pulando itens desativados; passa do primeiro para o último e vice-versa.
    /// Retorna se mudou.
    pub fn step(&mut self, items: &[Item], d: i32) -> bool {
        let n = items.len() as i32;
        let mut i = self.sel as i32;
        for _ in 0..n {
            i = (i + d).rem_euclid(n.max(1));
            if items[i as usize].enabled {
                let moved = i as usize != self.sel;
                self.sel = i as usize;
                return moved;
            }
        }
        false
    }
}

/// Desenha o painel. `s` é a escala da tela (HiDPI).
/// Dicas do rodapé: só confirmar e voltar (setas e direcional não precisam de explicação), com
/// os botões do controle se foi ele que mexeu no menu por último.
fn hint_keys(pad: bool) -> (&'static str, &'static str) {
    if pad { ("A", "B") } else { ("Enter", "Esc") }
}

/// Nível (0 a 100) dos itens de volume, lido do valor mostrado ("‹ 40% ›", "‹ mudo ›").
/// `None` nos outros itens e enquanto o volume do computador é lido ("…").
fn volume_level(it: &Item) -> Option<u8> {
    if !matches!(it.action, Action::Volume | Action::SysVolume) {
        return None;
    }
    if it.value.contains("mudo") {
        return Some(0);
    }
    let digits: String = it.value.chars().filter(char::is_ascii_digit).collect();
    digits.parse::<u8>().ok().map(|v| v.min(100))
}

#[allow(clippy::too_many_arguments)] // tudo o que o painel mostra; agrupar num struct só esconderia isso
pub fn draw(c: &mut Canvas, f: &mut Fonts, s: f32, title: &str, items: &[Item], sel: usize, pad_keys: bool, bat: Option<Battery>, pads: &[Pad]) {
    let (w, h) = (c.w as f32, c.h as f32);
    c.rect(0.0, 0.0, w, h, 0.0, [0, 0, 0, 110]);

    let pw = (340.0 * s).min(w * 0.6);
    let x0 = w - pw;
    c.rect(x0, 0.0, pw, h, 0.0, [12, 12, 16, 235]);
    c.rect(x0, 0.0, 1.0 * s, h, 0.0, [255, 255, 255, 30]);

    let pad = 24.0 * s;
    let inner = pw - pad * 2.0;
    let mut y = 40.0 * s;
    c.text(f, Weight::Medium, 11.0 * s, x0 + pad, y, DIM, "PAUSADO");
    if let Some(b) = bat {
        battery(c, f, s, w - pad, y, b);
    }
    y += 28.0 * s;
    for line in f.wrap(Weight::Medium, 19.0 * s, title, inner, 2) {
        c.text(f, Weight::Medium, 19.0 * s, x0 + pad, y, WHITE, &line);
        y += 24.0 * s;
    }
    // controles embaixo do título, um por linha, numerados quando há mais de um: com o nome,
    // dá para saber qual é qual
    if !pads.is_empty() {
        y += 2.0 * s;
        let many = pads.len() > 1;
        for (i, p) in pads.iter().take(4).enumerate() {
            pad_row(c, f, s, x0 + pad, w - pad, y, p, many.then_some(i + 1));
            y += 18.0 * s;
        }
        y -= 4.0 * s;
    }
    y += 16.0 * s;

    // os itens ocupam o espaço que sobra; em janelas baixas ficam mais justos
    // explicação do item selecionado (ajuste automático), acima da dica do rodapé; o espaço
    // fica reservado sempre que algum item tem uma, para a lista não pular ao navegar
    let ns = 11.5 * s;
    let nl = 15.5 * s;
    let note_lines = 5;
    let has_notes = items.iter().any(|it| it.note.is_some());
    let foot = 44.0 * s + if has_notes { nl * note_lines as f32 + 8.0 * s } else { 0.0 };
    let gap = 12.0 * s;
    let ih = ((h - y - foot - gap) / items.len() as f32).min(46.0 * s).max(30.0 * s);
    let fs = (ih * 0.33).clamp(12.0 * s, 15.0 * s);
    for (i, it) in items.iter().enumerate() {
        if it.action == Action::Quit {
            y += gap; // separa "sair" do resto
        }
        let (ix, iy, iw) = (x0 + pad - 10.0 * s, y, inner + 20.0 * s);
        let focused = i == sel;
        if focused {
            c.rect(ix, iy + 2.0 * s, iw, ih - 4.0 * s, 10.0 * s, WHITE);
        }
        let base = iy + ih / 2.0 + fs * 0.36;
        let col: Rgba = if !it.enabled {
            [255, 255, 255, 80]
        } else if focused {
            BLACK
        } else if it.action == Action::Quit {
            RED
        } else {
            WHITE
        };
        c.text(f, Weight::Medium, fs, ix + 14.0 * s, base, col, it.label);
        if !it.value.is_empty() {
            let vs = fs * 0.82;
            // volumes: só a barra, como no hub (◀ ▶ levam para trás ou para frente)
            if let Some(level) = volume_level(it) {
                let (bw, bh) = (110.0 * s, 4.0 * s);
                let bx = ix + iw - 18.0 * s - bw;
                let by = iy + ih / 2.0 - bh / 2.0;
                let (track, fill): (Rgba, Rgba) = if focused { ([0, 0, 0, 45], BLACK) } else { ([255, 255, 255, 45], [255, 255, 255, 200]) };
                c.rect(bx, by, bw, bh, bh / 2.0, track);
                let fw = bw * level as f32 / 100.0;
                if fw > 0.0 {
                    c.rect(bx, by, fw, bh, bh / 2.0, fill);
                }
                let k = 12.0 * s;
                c.rect(bx + fw - k / 2.0, by + bh / 2.0 - k / 2.0, k, k, k / 2.0, fill);
            } else {
                let vw = f.measure(Weight::Regular, vs, &it.value);
                let vc: Rgba = if focused { [0, 0, 0, 150] } else { [255, 255, 255, if it.enabled { 140 } else { 70 }] };
                c.text(f, Weight::Regular, vs, ix + iw - 14.0 * s - vw, base, vc, &it.value);
            }
        }
        y += ih;
    }

    if let Some(note) = items.get(sel).and_then(|it| it.note.as_deref()) {
        let mut ny = h - 44.0 * s - nl * (note_lines as f32 - 1.0);
        for line in f.wrap(Weight::Regular, ns, note, inner, note_lines) {
            c.text(f, Weight::Regular, ns, x0 + pad, ny, [255, 255, 255, 170], &line);
            ny += nl;
        }
    }

    let (ok, back) = hint_keys(pad_keys);
    let hint = format!("{ok} confirmar   {back} voltar ao jogo");
    let hs = 11.5 * s;
    let hw = f.measure(Weight::Regular, hs, &hint);
    let hx = if hw <= inner { x0 + pad } else { x0 + 8.0 * s };
    c.text(f, Weight::Regular, hs, hx, h - 22.0 * s, [255, 255, 255, 110], &hint);
}

/// Aviso curto no canto inferior esquerdo ("Estado salvo").
/// Bateria no canto do menu: ícone com o nível e a porcentagem, alinhados à direita em `right`.
/// Fica vermelha quando está fraca e fora da tomada; verde na tomada.
/// Devolve onde o desenho começa, à esquerda.
fn battery(c: &mut Canvas, f: &mut Fonts, s: f32, right: f32, base: f32, b: Battery) -> f32 {
    let low = !b.plugged && b.pct <= LOW;
    let col = if low { RED } else { DIM };
    let label = if b.plugged { format!("{}% · na tomada", b.pct) } else { format!("{}%", b.pct) };
    let fs = 11.0 * s;
    let tw = f.measure(Weight::Medium, fs, &label);
    c.text(f, Weight::Medium, fs, right - tw, base, col, &label);
    // corpo 20×10 com o polo à direita, a uns 6 px do texto
    let (bw, bh) = (20.0 * s, 10.0 * s);
    let (x, y) = (right - tw - 8.0 * s - bw - 2.0 * s, base - fs * 0.36 - bh / 2.0);
    let t = (1.2 * s).max(1.0);
    c.rect(x, y, bw, bh, 2.5 * s, col);
    c.rect(x + t, y + t, bw - 2.0 * t, bh - 2.0 * t, 1.5 * s, [12, 12, 16, 255]);
    c.rect(x + bw, y + bh * 0.3, 2.0 * s, bh * 0.4, 0.0, col);
    let fill = (bw - 4.0 * t) * (b.pct.min(100) as f32 / 100.0).max(0.08);
    let fc = if low { RED } else if b.plugged { GREEN } else { WHITE };
    c.rect(x + 2.0 * t, y + 2.0 * t, fill, bh - 4.0 * t, 1.0 * s, fc);
    x
}

/// Um controle numa linha: o desenho (verde no cabo, vermelho fraco), o número e o nome à
/// esquerda; a carga à direita ("80%", ou "com fio" sem bateria).
#[allow(clippy::too_many_arguments)]
fn pad_row(c: &mut Canvas, f: &mut Fonts, s: f32, x: f32, right: f32, base: f32, p: &Pad, n: Option<usize>) {
    let col = if p.low() { RED } else { DIM };
    let fs = 11.5 * s;
    let (gw, gh) = (PAD_GW * s, 11.0 * s);
    let y = base - fs * 0.36 - gh / 2.0;
    let gc = if p.low() { RED } else if p.plugged { GREEN } else { col };
    // corpo arredondado com duas "alças" e os dois botões vazados
    c.rect(x, y, gw, gh * 0.8, gh * 0.4, gc);
    c.rect(x + 1.0 * s, y + gh * 0.4, gw * 0.32, gh * 0.6, gh * 0.3, gc);
    c.rect(x + gw - 1.0 * s - gw * 0.32, y + gh * 0.4, gw * 0.32, gh * 0.6, gh * 0.3, gc);
    let d = 2.6 * s;
    c.rect(x + gw * 0.25 - d / 2.0, y + gh * 0.4 - d / 2.0, d, d, d / 2.0, [12, 12, 16, 255]);
    c.rect(x + gw * 0.75 - d / 2.0, y + gh * 0.4 - d / 2.0, d, d, d / 2.0, [12, 12, 16, 255]);
    let charge = match p.pct {
        Some(n) => format!("{n}%"),
        None => "com fio".to_string(),
    };
    let cw = f.measure(Weight::Medium, fs, &charge);
    c.text(f, Weight::Medium, fs, right - cw, base, col, &charge);
    let label = match n {
        Some(n) => format!("{n} · {}", p.name),
        None => p.name.clone(),
    };
    let lx = x + gw + 8.0 * s;
    let room = right - cw - 12.0 * s - lx;
    let label = f.wrap(Weight::Regular, fs, &label, room, 1).into_iter().next().unwrap_or_default();
    c.text(f, Weight::Regular, fs, lx, base, [255, 255, 255, 170], &label);
}

/// Largura do desenho do controle (sem a escala).
const PAD_GW: f32 = 18.0;

/// Atalhos por cima de tudo: controle e teclado lado a lado, o que está em uso primeiro.
pub fn draw_shortcuts(c: &mut Canvas, f: &mut Fonts, s: f32, pad_first: bool) {
    // no Windows o botão central não chega ao jogo (fica com o sistema): Start + Select primeiro
    const PAD: &[(&str, &str)] = if cfg!(windows) {
        &[
            ("Start + Select", "abre o menu"),
            ("Select + RB", "salva o estado"),
            ("Select + LB", "carrega o estado"),
            ("Select + Y", "tela cheia"),
        ]
    } else {
        &[
            ("Botão central", "abre o menu"),
            ("Segurar o botão central", "mostra estes atalhos"),
            ("Start + Select", "abre o menu"),
            ("Select + RB", "salva o estado"),
            ("Select + LB", "carrega o estado"),
            ("Select + Y", "tela cheia"),
        ]
    };
    const KEYS: &[(&str, &str)] = &[
        ("Esc", "abre o menu"),
        ("F1", "mostra estes atalhos"),
        ("F2", "salva o estado"),
        ("F4", "carrega o estado"),
        ("F11", "tela cheia"),
        ("F3", "scanlines"),
        ("F5", "reinicia o jogo"),
    ];
    let (w, h) = (c.w as f32, c.h as f32);
    c.rect(0.0, 0.0, w, h, 0.0, [0, 0, 0, 170]);
    let cols = if pad_first { [("CONTROLE", PAD), ("TECLADO", KEYS)] } else { [("TECLADO", KEYS), ("CONTROLE", PAD)] };
    let (cw, gap) = ((300.0 * s).min(w * 0.4), 40.0 * s);
    let row = 34.0 * s;
    let bw = cw * 2.0 + gap + 64.0 * s;
    let bh = 96.0 * s + row * 7.0 + 20.0 * s;
    let (bx, by) = ((w - bw) / 2.0, (h - bh) / 2.0);
    c.rect(bx, by, bw, bh, 18.0 * s, [16, 16, 22, 245]);
    c.text(f, Weight::Medium, 22.0 * s, bx + 32.0 * s, by + 48.0 * s, WHITE, "Atalhos");
    let close = if pad_first { "B fecha" } else { "Esc fecha" };
    let cs = 11.5 * s;
    let cwid = f.measure(Weight::Regular, cs, close);
    c.text(f, Weight::Regular, cs, bx + bw - 32.0 * s - cwid, by + 46.0 * s, [255, 255, 255, 120], close);
    for (i, (name, list)) in cols.iter().enumerate() {
        let x = bx + 32.0 * s + i as f32 * (cw + gap);
        let mut y = by + 84.0 * s;
        c.text(f, Weight::Medium, 11.0 * s, x, y, DIM, name);
        y += 26.0 * s;
        for (k, what) in list.iter() {
            let ks = 12.5 * s;
            let kw = f.measure(Weight::Medium, ks, k) + 16.0 * s;
            c.rect(x, y - ks - 4.0 * s, kw, ks + 11.0 * s, 6.0 * s, [255, 255, 255, 30]);
            c.text(f, Weight::Medium, ks, x + 8.0 * s, y, WHITE, k);
            c.text(f, Weight::Regular, ks, x + kw + 10.0 * s, y, [255, 255, 255, 170], what);
            y += row;
        }
    }
}

/// Controle desconectado no meio do jogo: pausa e pede para reconectar.
pub fn draw_pad_lost(c: &mut Canvas, f: &mut Fonts, s: f32, back: bool) {
    let (w, h) = (c.w as f32, c.h as f32);
    c.rect(0.0, 0.0, w, h, 0.0, [0, 0, 0, 190]);
    let (title, line) = if back {
        ("Controle conectado", "Aperte A para voltar ao jogo.")
    } else {
        ("Controle desconectado", "O jogo está pausado. Ligue o controle de novo e aperte A (ou Enter no teclado).")
    };
    let ts = 26.0 * s;
    let tw = f.measure(Weight::Medium, ts, title);
    c.text(f, Weight::Medium, ts, (w - tw) / 2.0, h / 2.0 - 6.0 * s, WHITE, title);
    let ls = 14.0 * s;
    let lines = f.wrap(Weight::Regular, ls, line, (520.0 * s).min(w * 0.8), 3);
    let mut y = h / 2.0 + 30.0 * s;
    for l in lines {
        let lw = f.measure(Weight::Regular, ls, &l);
        c.text(f, Weight::Regular, ls, (w - lw) / 2.0, y, [255, 255, 255, 180], &l);
        y += 20.0 * s;
    }
}

const GREEN: Rgba = [126, 224, 138, 255];

pub fn toast(c: &mut Canvas, f: &mut Fonts, s: f32, msg: &str) {
    let fs = 14.0 * s;
    let tw = f.measure(Weight::Medium, fs, msg);
    let (bw, bh) = (tw + 32.0 * s, 40.0 * s);
    let (x, y) = (20.0 * s, c.h as f32 - 20.0 * s - bh);
    c.rect(x, y, bw, bh, 12.0 * s, [12, 12, 16, 230]);
    c.text(f, Weight::Medium, fs, x + 16.0 * s, y + bh / 2.0 + fs * 0.36, WHITE, msg);
}

const GOLD: Rgba = [242, 193, 78, 255];

/// Lista de conquistas aberta por cima do menu.
pub struct CheevoView {
    pub p: GameProgress,
    pub sel: usize,
    /// Primeira linha visível (a lista rola para manter `sel` na tela).
    pub top: usize,
}

impl CheevoView {
    pub fn new(p: GameProgress) -> Self {
        Self { p, sel: 0, top: 0 }
    }

    /// Move a seleção. Retorna se mudou.
    pub fn step(&mut self, d: i32) -> bool {
        let n = self.p.achievements.len() as i32;
        let i = (self.sel as i32 + d).clamp(0, (n - 1).max(0)) as usize;
        let moved = i != self.sel;
        self.sel = i;
        moved
    }
}

/// Desenha a lista de conquistas. `when` transforma o momento do desbloqueio
/// (segundos desde 1970) em texto ("há 2 dias").
pub fn draw_cheevos(c: &mut Canvas, f: &mut Fonts, s: f32, v: &mut CheevoView, pad_keys: bool, when: impl Fn(i64) -> String) {
    let (w, h) = (c.w as f32, c.h as f32);
    c.rect(0.0, 0.0, w, h, 0.0, [0, 0, 0, 190]);

    let pw = (720.0 * s).min(w - 40.0 * s);
    let x0 = (w - pw) / 2.0;
    let (py, ph) = (24.0 * s, h - 48.0 * s);
    // opaco: o texto do jogo por trás atrapalharia a leitura
    c.rect(x0, py, pw, ph, 16.0 * s, [12, 12, 16, 255]);

    let pad = 26.0 * s;
    let inner = pw - pad * 2.0;
    let mut y = py + 36.0 * s;
    c.text(f, Weight::Medium, 11.0 * s, x0 + pad, y, DIM, "CONQUISTAS");
    y += 28.0 * s;
    let title = f.wrap(Weight::Medium, 20.0 * s, &v.p.title, inner, 1).pop().unwrap_or_default();
    c.text(f, Weight::Medium, 20.0 * s, x0 + pad, y, WHITE, &title);
    y += 24.0 * s;
    let (got, total) = (v.p.unlocked(), v.p.achievements.len());
    let summary = format!("{got} de {total} · {} de {} pts", v.p.points_unlocked(), v.p.points_total());
    c.text(f, Weight::Regular, 13.0 * s, x0 + pad, y, DIM, &summary);
    y += 12.0 * s;
    // barra de progresso
    let bw = inner;
    c.rect(x0 + pad, y, bw, 4.0 * s, 2.0 * s, [255, 255, 255, 30]);
    if total > 0 && got > 0 {
        c.rect(x0 + pad, y, (bw * got as f32 / total as f32).max(4.0 * s), 4.0 * s, 2.0 * s, GOLD);
    }
    y += 18.0 * s;

    let foot = 40.0 * s;
    let rh = 62.0 * s;
    let visible = (((py + ph - foot) - y) / rh).floor().max(1.0) as usize;
    if v.sel < v.top {
        v.top = v.sel;
    } else if v.sel >= v.top + visible {
        v.top = v.sel + 1 - visible;
    }
    for (i, a) in v.p.achievements.iter().enumerate().skip(v.top).take(visible) {
        let got = a.unlocked > 0;
        let focused = i == v.sel;
        let (rx, rw) = (x0 + pad - 10.0 * s, inner + 20.0 * s);
        if focused {
            c.rect(rx, y + 2.0 * s, rw, rh - 4.0 * s, 10.0 * s, [255, 255, 255, 34]);
        }
        // pontos no lugar do emblema: dourado se já é sua
        let (bx, bs) = (rx + 10.0 * s, 42.0 * s);
        let by = y + (rh - bs) / 2.0;
        c.rect(bx, by, bs, bs, 8.0 * s, if got { [242, 193, 78, 40] } else { [255, 255, 255, 14] });
        let pts = a.points.to_string();
        let fs = 15.0 * s;
        let tw = f.measure(Weight::Medium, fs, &pts);
        c.text(f, Weight::Medium, fs, bx + (bs - tw) / 2.0, by + bs / 2.0 + fs * 0.36, if got { GOLD } else { [255, 255, 255, 110] }, &pts);

        // à direita: quando foi, progresso ou "bloqueada"
        let right = if got {
            when(a.unlocked)
        } else if !a.progress.is_empty() {
            a.progress.clone()
        } else {
            "bloqueada".into()
        };
        let rs = 11.5 * s;
        let rwid = f.measure(Weight::Regular, rs, &right);
        let rcol: Rgba = if got { [242, 193, 78, 200] } else { [255, 255, 255, 110] };
        c.text(f, Weight::Regular, rs, rx + rw - 12.0 * s - rwid, y + rh / 2.0 + rs * 0.36, rcol, &right);

        let tx = bx + bs + 14.0 * s;
        let tmax = (rx + rw - 24.0 * s - rwid) - tx;
        let tcol: Rgba = if got || focused { WHITE } else { [255, 255, 255, 190] };
        let t = f.wrap(Weight::Medium, 14.5 * s, &a.title, tmax, 1).pop().unwrap_or_default();
        c.text(f, Weight::Medium, 14.5 * s, tx, y + 26.0 * s, tcol, &t);
        let d = f.wrap(Weight::Regular, 12.0 * s, &a.description, tmax, 1).pop().unwrap_or_default();
        c.text(f, Weight::Regular, 12.0 * s, tx, y + 45.0 * s, [255, 255, 255, 120], &d);
        y += rh;
    }
    if total == 0 {
        c.text(f, Weight::Regular, 14.0 * s, x0 + pad, y + 24.0 * s, DIM, "Nenhuma conquista para mostrar.");
    }

    let more = if v.top + visible < total { format!("   ·   {} abaixo", total - v.top - visible) } else { String::new() };
    let hint = format!("{} voltar{more}", hint_keys(pad_keys).1);
    c.text(f, Weight::Regular, 11.5 * s, x0 + pad, py + ph - 18.0 * s, [255, 255, 255, 110], &hint);
}

#[cfg(test)]
mod tests {
    use super::*;
    use arkan_cheevos::AchievementInfo;

    #[test]
    fn volume_bar_level() {
        let item = |action, value: &str| Item { action, label: "", value: value.into(), enabled: true, note: None };
        assert_eq!(volume_level(&item(Action::Volume, "‹ 40% ›")), Some(40));
        assert_eq!(volume_level(&item(Action::SysVolume, "‹ mudo ›")), Some(0));
        assert_eq!(volume_level(&item(Action::SysVolume, "…")), None);
        assert_eq!(volume_level(&item(Action::Scanlines, "‹ 40% ›")), None);
    }

    #[test]
    fn cheevo_view_scrolls_within_bounds() {
        let p = GameProgress {
            achievements: (0..5).map(|id| AchievementInfo { id, ..Default::default() }).collect(),
            ..Default::default()
        };
        let mut v = CheevoView::new(p);
        assert!(!v.step(-1));
        assert!(v.step(1));
        for _ in 0..10 {
            v.step(1);
        }
        assert_eq!(v.sel, 4);
        let mut c = Canvas::new(800, 300);
        let mut f = Fonts::new();
        draw_cheevos(&mut c, &mut f, 1.0, &mut v, false, |_| "ontem".into());
        // a seleção (última) continua visível depois de desenhar
        assert!(v.top > 0 && v.top <= 4);
    }

    #[test]
    fn menu_wraps_around_skipping_disabled() {
        let it = |enabled| Item { action: Action::Resume, label: "x", value: String::new(), enabled, note: None };
        let items = [it(true), it(false), it(true), it(true)];
        let mut m = Menu::new();
        // do primeiro, para cima, vai para o último
        assert!(m.step(&items, -1));
        assert_eq!(m.sel, 3);
        // do último, para baixo, volta ao primeiro
        assert!(m.step(&items, 1));
        assert_eq!(m.sel, 0);
        // pula o desativado
        assert!(m.step(&items, 1));
        assert_eq!(m.sel, 2);
    }
}
