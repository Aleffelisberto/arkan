//! Menu do Arkan durante o jogo: painel lateral que pausa o jogo (como no protótipo).

use crate::overlay::{Canvas, Fonts, Rgba, Weight, BLACK, DIM, RED, WHITE};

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
    /// PS2: troca a resolução interna (reabre o jogo no mesmo ponto)
    Resolution,
    /// PS2: liga/desliga o patch de widescreen (reabre o jogo no mesmo ponto)
    Widescreen,
    Quit,
}

pub struct Item {
    pub action: Action,
    pub label: &'static str,
    pub value: String,
    pub enabled: bool,
}

pub struct Menu {
    pub open: bool,
    pub sel: usize,
}

impl Menu {
    pub fn new() -> Self {
        Self { open: false, sel: 0 }
    }

    /// Move a seleção pulando itens desativados. Retorna se mudou.
    pub fn step(&mut self, items: &[Item], d: i32) -> bool {
        let n = items.len() as i32;
        let mut i = self.sel as i32;
        for _ in 0..n {
            i += d;
            if i < 0 || i >= n {
                return false;
            }
            if items[i as usize].enabled {
                self.sel = i as usize;
                return true;
            }
        }
        false
    }
}

/// Desenha o painel. `s` é a escala da tela (HiDPI).
pub fn draw(c: &mut Canvas, f: &mut Fonts, s: f32, title: &str, items: &[Item], sel: usize) {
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
    y += 28.0 * s;
    for line in f.wrap(Weight::Medium, 19.0 * s, title, inner, 2) {
        c.text(f, Weight::Medium, 19.0 * s, x0 + pad, y, WHITE, &line);
        y += 24.0 * s;
    }
    y += 16.0 * s;

    // os itens ocupam o espaço que sobra; em janelas baixas ficam mais justos
    let foot = 44.0 * s;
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
            let vw = f.measure(Weight::Regular, vs, &it.value);
            let vc: Rgba = if focused { [0, 0, 0, 150] } else { [255, 255, 255, if it.enabled { 140 } else { 70 }] };
            c.text(f, Weight::Regular, vs, ix + iw - 14.0 * s - vw, base, vc, &it.value);
        }
        y += ih;
    }

    let hint = "↑↓ escolher   Enter confirmar   Esc voltar ao jogo";
    let hs = 11.5 * s;
    let hw = f.measure(Weight::Regular, hs, hint);
    let hx = if hw <= inner { x0 + pad } else { x0 + 8.0 * s };
    c.text(f, Weight::Regular, hs, hx, h - 22.0 * s, [255, 255, 255, 110], hint);
}

/// Aviso curto no canto inferior esquerdo ("Estado salvo").
pub fn toast(c: &mut Canvas, f: &mut Fonts, s: f32, msg: &str) {
    let fs = 14.0 * s;
    let tw = f.measure(Weight::Medium, fs, msg);
    let (bw, bh) = (tw + 32.0 * s, 40.0 * s);
    let (x, y) = (20.0 * s, c.h as f32 - 20.0 * s - bh);
    c.rect(x, y, bw, bh, 12.0 * s, [12, 12, 16, 230]);
    c.text(f, Weight::Medium, fs, x + 16.0 * s, y + bh / 2.0 + fs * 0.36, WHITE, msg);
}
