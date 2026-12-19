//! Vibração do controle.
//!
//! O core pede a vibração pela interface do libretro (motor forte e fraco). No Linux e no
//! Windows ela vai pelo force feedback do gilrs (`Input::rumble`). No macOS o gilrs não tem
//! force feedback, então o pedido vai direto ao controle pelo HID, no protocolo de cada um
//! (os mesmos relatórios que os drivers HIDAPI do SDL mandam): Switch Pro (e controles no
//! modo Switch, como o GameSir Nova Lite), DualShock 4, DualSense e a interface própria dos
//! GameSir mais novos. Só por USB/receptor: por Bluetooth o DualShock e o DualSense pedem
//! outro formato, com CRC.
//!
//! As escritas no controle ficam numa thread separada: um controle lento ou desconectado
//! nunca segura um frame.

use std::sync::mpsc;
use std::time::Duration;

/// (motor forte, motor fraco), 0..=65535.
pub type Strength = (u16, u16);

pub struct Rumble {
    tx: Option<mpsc::Sender<Strength>>,
    thread: Option<std::thread::JoinHandle<()>>,
    last: Strength,
}

impl Rumble {
    pub fn new() -> Self {
        let (tx, rx) = mpsc::channel();
        let thread = if cfg!(target_os = "macos") {
            std::thread::Builder::new().name("vibracao".into()).spawn(move || hid::run(rx)).ok()
        } else {
            None
        };
        Self { tx: thread.is_some().then_some(tx), thread, last: (0, 0) }
    }

    /// Pede a força dos motores; só manda para o controle quando muda.
    pub fn set(&mut self, s: Strength) {
        if s == self.last {
            return;
        }
        self.last = s;
        if let Some(tx) = &self.tx {
            let _ = tx.send(s);
        }
    }

    /// Para a vibração e espera a última escrita (ao sair do jogo).
    pub fn stop(&mut self) {
        self.set((0, 0));
        self.tx = None;
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

impl Drop for Rumble {
    fn drop(&mut self) {
        self.stop();
    }
}

/// Testa a vibração sem jogo (`arkan-run --rumble-test`): motor forte, fraco e os dois.
pub fn test() {
    let mut r = Rumble::new();
    for (label, s) in [("forte", (0xFFFF, 0)), ("fraco", (0, 0xFFFF)), ("os dois", (0xFFFF, 0xFFFF))] {
        eprintln!("vibração: motor {label}");
        r.set(s);
        std::thread::sleep(Duration::from_millis(800));
        r.set((0, 0));
        std::thread::sleep(Duration::from_millis(400));
    }
    r.stop();
}

#[cfg(target_os = "macos")]
mod hid {
    use super::Strength;
    use std::sync::mpsc::{Receiver, RecvTimeoutError};
    use std::time::{Duration, Instant};

    /// Sem controle aberto, procura de novo no máximo a cada tanto (ligou o controle depois).
    const RESCAN: Duration = Duration::from_secs(3);

    #[derive(Clone, Copy, Debug, PartialEq)]
    enum Proto {
        /// Pro Controller e compatíveis (relatório 0x10, vibração HD codificada).
        Switch { bluetooth: bool },
        /// DualShock 4 por USB (relatório 0x05).
        Ds4,
        /// DualSense por USB (relatório 0x02).
        DualSense,
        /// Interface própria dos GameSir (página 0xFF7A, comando 0xA2 0x03).
        GameSir,
    }

    impl Proto {
        fn of(d: &hidapi::DeviceInfo) -> Option<Proto> {
            let bt = matches!(d.bus_type(), hidapi::BusType::Bluetooth);
            match (d.vendor_id(), d.product_id()) {
                (0x057e, 0x2009) if d.usage_page() == 0x01 => Some(Proto::Switch { bluetooth: bt }),
                (0x054c, 0x05c4 | 0x09cc) if !bt && d.usage_page() == 0x01 => Some(Proto::Ds4),
                (0x054c, 0x0ce6 | 0x0df2) if !bt && d.usage_page() == 0x01 => Some(Proto::DualSense),
                (0x3537, _) if d.usage_page() >= 0xFF00 => Some(Proto::GameSir),
                _ => None,
            }
        }

        fn priority(self) -> u8 {
            match self {
                Proto::Switch { .. } => 0,
                Proto::Ds4 => 1,
                Proto::DualSense => 2,
                Proto::GameSir => 3,
            }
        }

        /// De quanto em quanto tempo repetir o pedido enquanto vibra (o Switch para sozinho).
        fn refresh(self) -> Duration {
            match self {
                Proto::Switch { .. } => Duration::from_millis(50),
                _ => Duration::from_millis(1500),
            }
        }
    }

    struct Pad {
        dev: hidapi::HidDevice,
        proto: Proto,
        /// contador de pacotes do Switch (0..15)
        seq: u8,
    }

    /// Vibração HD do Switch: frequências fixas e amplitudes pela tabela da Nintendo
    /// (dekuNukem/Nintendo_Switch_Reverse_Engineering, rumble_data_table.md), como no SDL.
    /// Aproximada: a força escolhe a posição na tabela (101 degraus, 0 a 0xC8 na alta e 0x40 a
    /// 0x72 na baixa) em linha reta, sem a curva de amplitude dela; nos extremos bate com o SDL,
    /// e segundo o SDL os controles testados tratam qualquer valor acima de zero como "vibra".
    fn switch_side((strong, weak): Strength) -> [u8; 4] {
        if strong == 0 && weak == 0 {
            return [0x00, 0x01, 0x40, 0x40];
        }
        let hi_amp = ((weak as u32 * 100 / 65535) * 2) as u8; // 0..=0xC8, passos de 2
        let lo_amp: u16 = {
            let step = strong as u32 * 100 / 65535; // 0..=100
            let base = 0x40 + (step / 2) as u16; // 0x40..=0x72
            if step % 2 == 1 { 0x8000 | base } else { base }
        };
        let hi_freq: u16 = 0x0074;
        let lo_freq: u8 = 0x3D;
        [
            (hi_freq & 0xFF) as u8,
            hi_amp | ((hi_freq >> 8) & 0x01) as u8,
            lo_freq | ((lo_amp >> 8) & 0x80) as u8,
            (lo_amp & 0xFF) as u8,
        ]
    }

    impl Pad {
        fn open(api: &mut hidapi::HidApi) -> Option<Pad> {
            let _ = api.refresh_devices();
            let (info, proto) = api
                .device_list()
                .filter_map(|d| Proto::of(d).map(|p| (d, p)))
                .min_by_key(|(_, p)| p.priority())?;
            let dev = info.open_device(api).ok()?;
            eprintln!("vibração: {:?} ({:04x}:{:04x})", proto, info.vendor_id(), info.product_id());
            let mut pad = Pad { dev, proto, seq: 0 };
            if let Proto::Switch { .. } = proto {
                pad.switch_enable();
            }
            Some(pad)
        }

        fn switch_len(&self) -> usize {
            match self.proto {
                Proto::Switch { bluetooth: true } => 49,
                _ => 64,
            }
        }

        fn next_seq(&mut self) -> u8 {
            let s = self.seq;
            self.seq = (self.seq + 1) & 0x0F;
            s
        }

        /// Subcomando 0x48 (liga a vibração). A resposta (relatório 0x21) só vai para o log.
        fn switch_enable(&mut self) {
            let mut buf = vec![0u8; self.switch_len()];
            buf[0] = 0x01;
            buf[1] = self.next_seq();
            buf[2..6].copy_from_slice(&switch_side((0, 0)));
            buf[6..10].copy_from_slice(&switch_side((0, 0)));
            buf[10] = 0x48;
            buf[11] = 0x01;
            if self.dev.write(&buf).is_err() {
                eprintln!("vibração: o controle recusou o pedido para ligar a vibração");
                return;
            }
            let mut r = [0u8; 64];
            let t0 = Instant::now();
            while t0.elapsed() < Duration::from_millis(300) {
                match self.dev.read_timeout(&mut r, 100) {
                    Ok(n) if n > 14 && r[0] == 0x21 && r[14] == 0x48 => {
                        eprintln!("vibração: o controle confirmou (ack {:02x})", r[13]);
                        return;
                    }
                    Ok(_) => {}
                    Err(_) => return,
                }
            }
        }

        fn write(&mut self, s: Strength) -> bool {
            let (strong, weak) = ((s.0 >> 8) as u8, (s.1 >> 8) as u8);
            let buf: Vec<u8> = match self.proto {
                Proto::Switch { .. } => {
                    let mut b = vec![0u8; self.switch_len()];
                    b[0] = 0x10;
                    b[1] = self.next_seq();
                    let side = switch_side(s);
                    b[2..6].copy_from_slice(&side);
                    b[6..10].copy_from_slice(&side);
                    b
                }
                Proto::Ds4 => {
                    let mut b = vec![0u8; 32];
                    b[0] = 0x05;
                    // vibração + luz: controles compatíveis só aceitam os dois juntos (SDL)
                    b[1] = 0x07;
                    b[4] = weak;
                    b[5] = strong;
                    b[8] = 0x40; // luz azul fraca, a de sempre
                    b
                }
                Proto::DualSense => {
                    let mut b = vec![0u8; 48];
                    b[0] = 0x02;
                    b[1] = 0x01 | 0x02; // vibração no modo compatível, sem os hápticos por áudio
                    b[3] = weak;
                    b[4] = strong;
                    b
                }
                Proto::GameSir => {
                    let mut b = vec![0u8; 64];
                    b[0] = 0xA2;
                    b[1] = 0x03;
                    b[2] = strong;
                    b[3] = weak;
                    b
                }
            };
            self.dev.write(&buf).is_ok()
        }
    }

    pub fn run(rx: Receiver<Strength>) {
        let mut api = match hidapi::HidApi::new() {
            Ok(a) => a,
            Err(e) => {
                eprintln!("vibração desativada: {e}");
                return;
            }
        };
        // sem exclusividade: a leitura dos botões (gilrs) e o hub continuam vendo o controle
        api.set_open_exclusive(false);
        let mut pad: Option<Pad> = None;
        let mut want: Strength = (0, 0);
        let mut sent: Option<Strength> = None;
        let mut sent_at = Instant::now();
        let mut scanned: Option<Instant> = None;
        let mut done = false;
        while !done {
            let wait = match &pad {
                Some(p) if want != (0, 0) => p.proto.refresh(),
                _ => Duration::from_millis(1500),
            };
            match rx.recv_timeout(wait) {
                Ok(s) => want = s,
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => {
                    want = (0, 0);
                    done = true;
                }
            }
            // fica só com o pedido mais recente
            while let Ok(s) = rx.try_recv() {
                want = s;
            }
            if pad.is_none() && want != (0, 0) && scanned.is_none_or(|t| t.elapsed() >= RESCAN) {
                scanned = Some(Instant::now());
                pad = Pad::open(&mut api);
                sent = None;
            }
            let Some(p) = pad.as_mut() else { continue };
            let refresh = want != (0, 0) && sent_at.elapsed() >= p.proto.refresh();
            if sent != Some(want) || refresh {
                if p.write(want) {
                    sent = Some(want);
                    sent_at = Instant::now();
                } else {
                    // desconectou: procura de novo no próximo pedido
                    pad = None;
                    scanned = None;
                }
            }
        }
    }

    #[cfg(test)]
    mod tests {
        use super::switch_side;

        #[test]
        fn switch_rumble_matches_sdl_table() {
            assert_eq!(switch_side((0, 0)), [0x00, 0x01, 0x40, 0x40]);
            // máximo: amplitude alta 0xC8, baixa 0x0072 (tabela do SDL)
            assert_eq!(switch_side((0xFFFF, 0xFFFF)), [0x74, 0xC8, 0x3D, 0x72]);
            // só o motor forte: alta zerada, baixa no máximo
            assert_eq!(switch_side((0xFFFF, 0)), [0x74, 0x00, 0x3D, 0x72]);
        }
    }
}

#[cfg(not(target_os = "macos"))]
mod hid {
    pub fn run(_rx: std::sync::mpsc::Receiver<super::Strength>) {}
}
