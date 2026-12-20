//! Camada de interface por cima do jogo (menu, avisos), desenhada na CPU numa
//! imagem RGBA do tamanho da janela e enviada para a GPU só quando muda.

use fontdue::{Font, FontSettings, Metrics};
use std::collections::HashMap;

pub type Rgba = [u8; 4];

pub const WHITE: Rgba = [244, 244, 246, 255];
pub const BLACK: Rgba = [0, 0, 0, 255];
pub const DIM: Rgba = [255, 255, 255, 158];
pub const RED: Rgba = [255, 138, 138, 255];

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub enum Weight {
    Regular,
    Medium,
}

pub struct Fonts {
    regular: Font,
    medium: Font,
    cache: HashMap<(Weight, char, u32), (Metrics, Vec<u8>)>,
}

impl Fonts {
    pub fn new() -> Self {
        let load = |b: &[u8]| Font::from_bytes(b, FontSettings::default()).expect("fonte embutida válida");
        Self {
            regular: load(include_bytes!("../assets/Figtree-Regular.ttf")),
            medium: load(include_bytes!("../assets/Figtree-Medium.ttf")),
            cache: HashMap::new(),
        }
    }

    fn font(&self, w: Weight) -> &Font {
        match w {
            Weight::Regular => &self.regular,
            Weight::Medium => &self.medium,
        }
    }

    fn glyph(&mut self, w: Weight, c: char, px: f32) -> &(Metrics, Vec<u8>) {
        let key = (w, c, (px * 4.0) as u32);
        if !self.cache.contains_key(&key) {
            let g = self.font(w).rasterize(c, px);
            self.cache.insert(key, g);
        }
        &self.cache[&key]
    }

    pub fn measure(&mut self, w: Weight, px: f32, s: &str) -> f32 {
        s.chars().map(|c| self.glyph(w, c, px).0.advance_width).sum()
    }

    /// Quebra o texto em linhas que cabem em `max` pixels (no máximo `lines` linhas, com reticências).
    pub fn wrap(&mut self, w: Weight, px: f32, s: &str, max: f32, lines: usize) -> Vec<String> {
        let mut out: Vec<String> = vec![];
        let mut cur = String::new();
        for word in s.split_whitespace() {
            let cand = if cur.is_empty() { word.to_string() } else { format!("{cur} {word}") };
            if self.measure(w, px, &cand) <= max || cur.is_empty() {
                cur = cand;
            } else {
                out.push(std::mem::replace(&mut cur, word.to_string()));
            }
        }
        if !cur.is_empty() {
            out.push(cur);
        }
        if out.len() > lines {
            out.truncate(lines);
            let last = out.last_mut().unwrap();
            while !last.is_empty() && self.measure(w, px, &format!("{last}…")) > max {
                last.pop();
            }
            last.push('…');
        }
        out
    }
}

pub struct Canvas {
    pub w: u32,
    pub h: u32,
    pub px: Vec<u8>,
}

impl Canvas {
    pub fn new(w: u32, h: u32) -> Self {
        Self { w, h, px: vec![0; (w * h * 4) as usize] }
    }

    /// Mistura uma cor sobre o pixel (alfa não pré-multiplicado).
    fn blend(&mut self, x: i32, y: i32, c: Rgba, cov: f32) {
        if x < 0 || y < 0 || x >= self.w as i32 || y >= self.h as i32 {
            return;
        }
        let a = cov * c[3] as f32 / 255.0;
        if a <= 0.0 {
            return;
        }
        let i = ((y as u32 * self.w + x as u32) * 4) as usize;
        let d = &mut self.px[i..i + 4];
        let da = d[3] as f32 / 255.0;
        let oa = a + da * (1.0 - a);
        for k in 0..3 {
            let v = (c[k] as f32 * a + d[k] as f32 * da * (1.0 - a)) / oa;
            d[k] = v.round().clamp(0.0, 255.0) as u8;
        }
        d[3] = (oa * 255.0).round() as u8;
    }

    /// Retângulo com cantos arredondados e borda suavizada.
    pub fn rect(&mut self, x: f32, y: f32, w: f32, h: f32, r: f32, c: Rgba) {
        let (cx, cy, hw, hh) = (x + w / 2.0, y + h / 2.0, w / 2.0, h / 2.0);
        let r = r.min(hw).min(hh);
        for py in (y.floor() as i32)..(y + h).ceil() as i32 {
            for px in (x.floor() as i32)..(x + w).ceil() as i32 {
                let qx = (px as f32 + 0.5 - cx).abs() - (hw - r);
                let qy = (py as f32 + 0.5 - cy).abs() - (hh - r);
                let d = (qx.max(0.0).powi(2) + qy.max(0.0).powi(2)).sqrt() + qx.max(qy).min(0.0) - r;
                let cov = (0.5 - d).clamp(0.0, 1.0);
                self.blend(px, py, c, cov);
            }
        }
    }

    /// Escreve texto com a linha de base em `y`. Retorna a largura.
    pub fn text(&mut self, f: &mut Fonts, w: Weight, px: f32, x: f32, y: f32, c: Rgba, s: &str) -> f32 {
        let mut pen = x;
        for ch in s.chars() {
            let (m, bmp) = f.glyph(w, ch, px).clone();
            let gx = (pen + m.xmin as f32).round() as i32;
            let gy = (y - (m.height as i32 + m.ymin) as f32).round() as i32;
            for j in 0..m.height {
                for i in 0..m.width {
                    let cov = bmp[j * m.width + i];
                    if cov > 0 {
                        self.blend(gx + i as i32, gy + j as i32, c, cov as f32 / 255.0);
                    }
                }
            }
            pen += m.advance_width;
        }
        pen - x
    }
}
