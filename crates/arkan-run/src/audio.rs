//! Saída de áudio: recebe i16 estéreo na taxa do core e reamostra para a taxa do dispositivo.
//!
//! A emulação é cadenciada por relógio, então o buffer tende a encher ou esvaziar
//! devagar. O reamostrador corrige isso ajustando a taxa em até ±0,5% conforme o
//! nível do buffer (controle de taxa dinâmico), o que evita estalos sem distorção audível.

#[cfg(feature = "audio")]
mod imp {
    use anyhow::{bail, Context, Result};
    use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
    use std::collections::VecDeque;
    use std::sync::{Arc, Mutex};

    type Queue = Arc<Mutex<VecDeque<[f32; 2]>>>;

    pub struct Audio {
        queue: Queue,
        /// multiplicador do volume do jogo (ver `set_volume`)
        gain: f32,
        max_frames: usize,
        _stream: Option<cpal::Stream>,
    }

    impl Audio {
        pub fn new(in_rate: f64) -> Self {
            let queue: Queue = Arc::new(Mutex::new(VecDeque::with_capacity(16384)));
            let max_frames = (in_rate * 0.25) as usize;
            match open(in_rate, queue.clone()) {
                Ok(stream) => Self { queue, gain: 1.0, max_frames, _stream: Some(stream) },
                Err(e) => {
                    eprintln!("áudio desativado: {e:#}");
                    Self { queue, gain: 1.0, max_frames, _stream: None }
                }
            }
        }

        /// Volume do jogo, 0 a 100. Em curva (o quadrado): o ouvido percebe volume assim, e os
        /// passos de baixo ficam úteis para jogar baixinho.
        pub fn set_volume(&mut self, v: u8) {
            self.gain = super::gain(v);
        }

        pub fn push(&self, samples: &[i16]) {
            if self._stream.is_none() {
                return;
            }
            let g = self.gain / 32768.0;
            let mut q = self.queue.lock().unwrap();
            q.extend(samples.chunks_exact(2).map(|s| [s[0] as f32 * g, s[1] as f32 * g]));
            // Se o dispositivo travou, descarta o excesso em vez de acumular atraso.
            if q.len() > self.max_frames {
                let excess = q.len() - self.max_frames;
                q.drain(..excess);
            }
        }
    }

    fn open(in_rate: f64, queue: Queue) -> Result<cpal::Stream> {
        let host = cpal::default_host();
        let device = host.default_output_device().context("nenhuma saída de áudio")?;
        let supported = device.default_output_config()?;
        let out_rate = supported.sample_rate().0 as f64;
        let channels = supported.channels() as usize;
        let config: cpal::StreamConfig = supported.config();
        let rs = Resampler::new(in_rate, out_rate);
        let stream = match supported.sample_format() {
            cpal::SampleFormat::F32 => build::<f32>(&device, &config, channels, queue, rs)?,
            cpal::SampleFormat::I16 => build::<i16>(&device, &config, channels, queue, rs)?,
            cpal::SampleFormat::U16 => build::<u16>(&device, &config, channels, queue, rs)?,
            other => bail!("formato de áudio {other:?} não suportado"),
        };
        stream.play()?;
        eprintln!("áudio: {in_rate:.0} Hz → {out_rate:.0} Hz, {channels} canais");
        Ok(stream)
    }

    fn build<T>(
        device: &cpal::Device,
        config: &cpal::StreamConfig,
        channels: usize,
        queue: Queue,
        mut rs: Resampler,
    ) -> Result<cpal::Stream>
    where
        T: cpal::SizedSample + cpal::FromSample<f32>,
    {
        let stream = device.build_output_stream(
            config,
            move |out: &mut [T], _| {
                let mut q = queue.lock().unwrap();
                for frame in out.chunks_mut(channels) {
                    let [l, r] = rs.next(&mut q);
                    // Mono: a média; estéreo ou mais: L e R nos dois primeiros, silêncio no
                    // resto (centro, LFE e surround não recebem cópia do estéreo).
                    if channels == 1 {
                        frame[0] = T::from_sample((l + r) * 0.5);
                        continue;
                    }
                    for (i, s) in frame.iter_mut().enumerate() {
                        *s = T::from_sample(match i {
                            0 => l,
                            1 => r,
                            _ => 0.0,
                        });
                    }
                }
            },
            |e| eprintln!("erro de áudio: {e}"),
            None,
        )?;
        Ok(stream)
    }

    struct Resampler {
        base: f64,
        target: f64,
        pos: f64,
        prev: [f32; 2],
        cur: [f32; 2],
    }

    impl Resampler {
        fn new(in_rate: f64, out_rate: f64) -> Self {
            // ~64 ms de folga no buffer.
            Self { base: in_rate / out_rate, target: in_rate * 0.064, pos: 0.0, prev: [0.0; 2], cur: [0.0; 2] }
        }

        fn next(&mut self, q: &mut VecDeque<[f32; 2]>) -> [f32; 2] {
            let fill = ((q.len() as f64 - self.target) / self.target).clamp(-1.0, 1.0);
            self.pos += self.base * (1.0 + 0.005 * fill);
            while self.pos >= 1.0 {
                self.pos -= 1.0;
                self.prev = self.cur;
                if let Some(s) = q.pop_front() {
                    self.cur = s;
                }
            }
            let t = self.pos as f32;
            [self.prev[0] + (self.cur[0] - self.prev[0]) * t, self.prev[1] + (self.cur[1] - self.prev[1]) * t]
        }
    }
}

#[cfg(not(feature = "audio"))]
mod imp {
    pub struct Audio;

    impl Audio {
        pub fn new(_in_rate: f64) -> Self {
            eprintln!("áudio: compilado sem a feature \"audio\"");
            Audio
        }

        pub fn set_volume(&mut self, _v: u8) {}

        pub fn push(&self, _samples: &[i16]) {}
    }
}

/// Volume (0 a 100) para multiplicador do som.
#[cfg_attr(not(feature = "audio"), allow(dead_code))]
fn gain(v: u8) -> f32 {
    let x = v.min(100) as f32 / 100.0;
    x * x
}

#[cfg(test)]
mod tests {
    #[test]
    fn volume_curve() {
        assert_eq!(super::gain(0), 0.0);
        assert_eq!(super::gain(100), 1.0);
        assert!((super::gain(50) - 0.25).abs() < 1e-6);
        assert_eq!(super::gain(250), 1.0);
    }
}

pub use imp::Audio;
