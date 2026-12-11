use crate::Frame;

/// Formatos de pixel que um core libretro pode pedir via `SET_PIXEL_FORMAT`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PixelFormat {
    /// Padrão do libretro quando o core não pede nada.
    Rgb1555,
    Xrgb8888,
    Rgb565,
}

impl PixelFormat {
    pub fn from_raw(v: u32) -> Option<Self> {
        match v {
            0 => Some(Self::Rgb1555),
            1 => Some(Self::Xrgb8888),
            2 => Some(Self::Rgb565),
            _ => None,
        }
    }

    pub fn bytes_per_pixel(self) -> usize {
        match self {
            Self::Xrgb8888 => 4,
            Self::Rgb1555 | Self::Rgb565 => 2,
        }
    }
}

#[inline]
fn expand5(v: u16) -> u8 {
    let v = (v & 0x1f) as u8;
    (v << 3) | (v >> 2)
}

#[inline]
fn expand6(v: u16) -> u8 {
    let v = (v & 0x3f) as u8;
    (v << 2) | (v >> 4)
}

/// Converte um frame do core (com `pitch` em bytes por linha) para RGBA8 compacto.
pub(crate) fn convert(fmt: PixelFormat, src: &[u8], width: u32, height: u32, pitch: usize, out: &mut Frame) {
    let (w, h) = (width as usize, height as usize);
    out.width = width;
    out.height = height;
    out.rgba.resize(w * h * 4, 0);

    for y in 0..h {
        let row = &src[y * pitch..];
        let dst = &mut out.rgba[y * w * 4..(y + 1) * w * 4];
        match fmt {
            PixelFormat::Xrgb8888 => {
                for (x, px) in dst.chunks_exact_mut(4).enumerate() {
                    let p = u32::from_ne_bytes([row[x * 4], row[x * 4 + 1], row[x * 4 + 2], row[x * 4 + 3]]);
                    px.copy_from_slice(&[(p >> 16) as u8, (p >> 8) as u8, p as u8, 255]);
                }
            }
            PixelFormat::Rgb565 => {
                for (x, px) in dst.chunks_exact_mut(4).enumerate() {
                    let p = u16::from_ne_bytes([row[x * 2], row[x * 2 + 1]]);
                    px.copy_from_slice(&[expand5(p >> 11), expand6(p >> 5), expand5(p), 255]);
                }
            }
            PixelFormat::Rgb1555 => {
                for (x, px) in dst.chunks_exact_mut(4).enumerate() {
                    let p = u16::from_ne_bytes([row[x * 2], row[x * 2 + 1]]);
                    px.copy_from_slice(&[expand5(p >> 10), expand5(p >> 5), expand5(p), 255]);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn xrgb8888_respects_pitch() {
        // 2x2 com pitch de 12 bytes (4 de padding por linha).
        let mut src = vec![0u8; 24];
        let put = |src: &mut Vec<u8>, off: usize, p: u32| src[off..off + 4].copy_from_slice(&p.to_ne_bytes());
        put(&mut src, 0, 0x00FF0000);
        put(&mut src, 4, 0x0000FF00);
        put(&mut src, 12, 0x000000FF);
        put(&mut src, 16, 0x00FFFFFF);
        let mut f = Frame::default();
        convert(PixelFormat::Xrgb8888, &src, 2, 2, 12, &mut f);
        assert_eq!(f.rgba, [255, 0, 0, 255, 0, 255, 0, 255, 0, 0, 255, 255, 255, 255, 255, 255]);
    }

    #[test]
    fn rgb565_expands_to_full_range() {
        let white = 0xFFFFu16.to_ne_bytes();
        let red = 0xF800u16.to_ne_bytes();
        let src = [white[0], white[1], red[0], red[1]];
        let mut f = Frame::default();
        convert(PixelFormat::Rgb565, &src, 2, 1, 4, &mut f);
        assert_eq!(f.rgba, [255, 255, 255, 255, 255, 0, 0, 255]);
    }

    #[test]
    fn rgb1555_green() {
        let g = (0x1fu16 << 5).to_ne_bytes();
        let mut f = Frame::default();
        convert(PixelFormat::Rgb1555, &g, 1, 1, 2, &mut f);
        assert_eq!(f.rgba, [0, 255, 0, 255]);
    }
}
