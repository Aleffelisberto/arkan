//! Controles que o gilrs lê errado no macOS, lidos direto pelo HID.
//!
//! O Pro Controller (e controles no modo Switch, como o GameSir Nova Lite) manda o estado no
//! relatório 0x30 da Nintendo, mas o descritor HID que ele declara descreve outro formato. O
//! macOS e o gilrs seguem o descritor e leem lixo: o contador do relatório vira botões
//! apertando sozinhos. Aqui o relatório é decodificado como o SDL faz (formato documentado em
//! dekuNukem/Nintendo_Switch_Reverse_Engineering) e sai com os mesmos nomes de botão e eixo
//! do gilrs, para o runtime e o hub tratarem igual aos outros controles.
//!
//! No Linux o driver `hid-nintendo` do kernel já entrega o controle certo pelo gilrs: lá
//! `spawn` não faz nada e `ours` é sempre falso.

use gilrs::{Axis, Button};

#[derive(Clone, Debug, PartialEq)]
pub enum Event {
    Connected(String),
    Disconnected,
    Button(Button, bool),
    /// Eixos como no gilrs: -1..1, y positivo para cima.
    Axis(Axis, f32),
    /// A carga mudou.
    Power(Power),
}

/// Carga de um controle, do jeito que cada sistema conta. `pct` falta quando só se sabe que
/// está ligado no cabo (controle com fio, sem bateria, ou um que não diz a carga).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Power {
    pub pct: Option<u8>,
    /// Ligado no cabo: carregando, carregado ou com fio.
    pub plugged: bool,
}

impl Power {
    /// O que o gilrs sabe (Linux e Windows; no macOS ele não sabe nada).
    pub fn from_gilrs(p: gilrs::PowerInfo) -> Option<Power> {
        use gilrs::PowerInfo::*;
        match p {
            Unknown => None,
            Wired => Some(Power { pct: None, plugged: true }),
            Discharging(n) => Some(Power { pct: Some(n.min(100)), plugged: false }),
            Charging(n) => Some(Power { pct: Some(n.min(100)), plugged: true }),
            Charged => Some(Power { pct: Some(100), plugged: true }),
        }
    }
}

/// Nome curto de um controle, do nome que o sistema dá: sem "Wireless Controller" e afins, que
/// todos têm e só ocupam espaço. O controle de PS4 se chama só "Wireless Controller".
pub fn short_name(n: &str) -> String {
    let n = n.trim();
    let lower = n.to_lowercase();
    if lower == "wireless controller" || lower.contains("dualshock") {
        return "DualShock 4".into();
    }
    if lower.contains("dualsense") {
        return "DualSense".into();
    }
    if lower.contains("xbox") {
        return "Xbox".into();
    }
    if lower == "pro controller" {
        return "Pro Controller".into();
    }
    let mut s = n.to_string();
    for suffix in [" Wireless Controller", " Wireless Gamepad", " Controller", " Gamepad"] {
        if s.len() > suffix.len() && s.to_lowercase().ends_with(&suffix.to_lowercase()) {
            s.truncate(s.len() - suffix.len());
            break;
        }
    }
    if s.is_empty() { "Controle".into() } else { s }
}

/// Carga dos controles que o macOS conhece (Xbox, DualSense, Pro Controller pelo Bluetooth),
/// pelo nome. Vazio nos outros sistemas, onde o gilrs já diz (`Power::from_gilrs`).
///
/// Chamar na thread principal, como `claim_system_buttons`.
pub fn system_power() -> Vec<(String, Power)> {
    #[cfg(target_os = "macos")]
    unsafe {
        use objc2_game_controller::{GCController, GCDevice, GCDeviceBatteryState};
        let mut v = Vec::new();
        for c in GCController::controllers().iter() {
            let Some(b) = c.battery() else { continue };
            let state = b.batteryState();
            if state == GCDeviceBatteryState::Unknown {
                continue;
            }
            let pct = (b.batteryLevel().clamp(0.0, 1.0) * 100.0).round() as u8;
            let plugged = state == GCDeviceBatteryState::Charging || state == GCDeviceBatteryState::Full;
            let name = c.vendorName().map(|n| n.to_string()).unwrap_or_else(|| "Controle".into());
            v.push((name, Power { pct: Some(pct), plugged }));
        }
        v
    }
    #[cfg(not(target_os = "macos"))]
    Vec::new()
}

const NINTENDO: u16 = 0x057e;
const PRO_CONTROLLER: u16 = 0x2009;

/// O controle é lido por este crate: os eventos do gilrs para ele devem ser ignorados.
pub fn ours(vendor: Option<u16>, product: Option<u16>) -> bool {
    cfg!(target_os = "macos") && vendor == Some(NINTENDO) && product == Some(PRO_CONTROLLER)
}

/// Lê os controles numa thread própria, para sempre, chamando `f` a cada mudança. Procura de
/// novo quando o controle é desligado ou trocado de modo.
///
/// `gamesir`: endereços Bluetooth dos GameSir no modo Switch, que por lá não se distinguem de um
/// Pro Controller (ver `is_gamesir`).
pub fn spawn(gamesir: Vec<String>, f: impl FnMut(Event) + Send + 'static) {
    #[cfg(target_os = "macos")]
    {
        let _ = std::thread::Builder::new().name("pro-controller".into()).spawn(move || switch::run(&gamesir, f));
    }
    #[cfg(not(target_os = "macos"))]
    let _ = (gamesir, f);
}

/// Dois endereços Bluetooth iguais, seja qual for a escrita ("AA:BB:…", "aa-bb-…", "aabb…").
#[cfg(any(target_os = "macos", test))]
fn same_address(a: &str, b: &str) -> bool {
    let hex = |s: &str| s.chars().filter(char::is_ascii_hexdigit).map(|c| c.to_ascii_lowercase()).collect::<String>();
    let a = hex(a);
    a.len() == 12 && a == hex(b)
}

/// Um controle no modo Switch é GameSir? Pelo USB (cabo ou receptor) ele mantém a interface
/// própria; pelo Bluetooth ela some e sobra o endereço, que o jogador anota em `gamesir.json`.
#[cfg(any(target_os = "macos", test))]
fn is_gamesir(own_interface: bool, serial: Option<&str>, known: &[String]) -> bool {
    own_interface || serial.is_some_and(|s| known.iter().any(|k| same_address(k, s)))
}

/// Pede ao macOS que os botões do controle fiquem com o Arkan. Controles que o sistema
/// reconhece como de jogo (Pro Controller, modo Switch, DualSense, Xbox) têm gestos próprios: o
/// Home abre a Central de Controle e o Captura tira print. Um app de jogo pode pedir que esses
/// botões cheguem só a ele enquanto estiver na frente (`preferredSystemGestureState`).
///
/// Chamar de tempos em tempos na thread principal (vale para os controles conectados agora;
/// um controle ligado depois precisa da próxima chamada). Barato: só percorre os botões.
pub fn claim_system_buttons() {
    #[cfg(target_os = "macos")]
    unsafe {
        use objc2_game_controller::{GCController, GCSystemGestureState};
        let list = GCController::controllers();
        if std::env::var_os("ARKAN_PAD_DEBUG").is_some() {
            eprintln!("[pad] GameController vê {} controle(s)", list.count());
        }
        for c in list.iter() {
            let buttons = c.physicalInputProfile().buttons();
            for b in buttons.allValues().iter() {
                if b.preferredSystemGestureState() != GCSystemGestureState::Disabled {
                    b.setPreferredSystemGestureState(GCSystemGestureState::Disabled);
                    if std::env::var_os("ARKAN_PAD_DEBUG").is_some() {
                        eprintln!("[pad] reservado: {}", b.localizedName().map(|n| n.to_string()).unwrap_or_default());
                    }
                }
            }
        }
    }
}

/// Botões no relatório 0x30: (byte, bit, botão pela posição, como o gilrs nomeia).
/// No layout da Nintendo o B fica embaixo (South) e o A à direita (East).
const BUTTONS: [(usize, u8, Button); 17] = [
    (3, 0x01, Button::West),          // Y
    (3, 0x02, Button::North),         // X
    (3, 0x04, Button::South),         // B
    (3, 0x08, Button::East),          // A
    (3, 0x40, Button::RightTrigger),  // R
    (3, 0x80, Button::RightTrigger2), // ZR
    (4, 0x01, Button::Select),        // -
    (4, 0x02, Button::Start),         // +
    (4, 0x04, Button::RightThumb),
    (4, 0x08, Button::LeftThumb),
    (4, 0x10, Button::Mode), // Home
    (5, 0x01, Button::DPadDown),
    (5, 0x02, Button::DPadUp),
    (5, 0x04, Button::DPadRight),
    (5, 0x08, Button::DPadLeft),
    (5, 0x40, Button::LeftTrigger),  // L
    (5, 0x80, Button::LeftTrigger2), // ZL
];

/// Calibração de um analógico, em unidades cruas de 12 bits.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Cal {
    center: (u16, u16),
    above: (u16, u16),
    below: (u16, u16),
}

impl Default for Cal {
    fn default() -> Self {
        Cal { center: (0x800, 0x800), above: (0x600, 0x600), below: (0x600, 0x600) }
    }
}

impl Cal {
    /// Três trios de 12 bits na ordem da memória do controle.
    fn triples(d: &[u8]) -> [(u16, u16); 3] {
        let t = |i: usize| {
            let (a, b, c) = (d[i] as u16, d[i + 1] as u16, d[i + 2] as u16);
            (a | ((b & 0x0F) << 8), (b >> 4) | (c << 4))
        };
        [t(0), t(3), t(6)]
    }

    /// Calibração de fábrica do analógico esquerdo (0x603D): acima, centro, abaixo.
    fn left(d: &[u8]) -> Cal {
        let [above, center, below] = Self::triples(d);
        Cal { center, above, below }
    }

    /// Do direito (0x6046): centro, abaixo, acima.
    fn right(d: &[u8]) -> Cal {
        let [center, below, above] = Self::triples(d);
        Cal { center, above, below }
    }

    /// Controles compatíveis às vezes devolvem memória vazia (0xFFF) ou zerada.
    fn plausible(&self) -> bool {
        let c = |v: u16| (0x400..=0xC00).contains(&v);
        let r = |v: u16| (0x200..=0xA00).contains(&v);
        c(self.center.0) && c(self.center.1) && r(self.above.0) && r(self.above.1) && r(self.below.0) && r(self.below.1)
    }

    fn axis(raw: u16, center: u16, above: u16, below: u16) -> f32 {
        let d = raw as f32 - center as f32;
        let v = if d >= 0.0 { d / above as f32 } else { d / below as f32 };
        v.clamp(-1.0, 1.0)
    }

    /// (x, y) de -1 a 1, y para cima (no Switch o valor cru cresce para cima também).
    fn apply(&self, raw: (u16, u16)) -> (f32, f32) {
        let x = Self::axis(raw.0, self.center.0, self.above.0, self.below.0);
        let y = Self::axis(raw.1, self.center.1, self.above.1, self.below.1);
        // zona morta pequena e redonda: o analógico em repouso nunca fica exatamente no centro.
        // Medida pela distância do centro, não eixo a eixo, para não puxar as diagonais leves
        // para a cruz (ver "Analógicos" em docs/decisoes.md)
        if x.hypot(y) < 0.08 {
            (0.0, 0.0)
        } else {
            (x, y)
        }
    }
}

/// Valores crus dos dois analógicos no relatório 0x30 (12 bits cada).
fn sticks(r: &[u8]) -> ((u16, u16), (u16, u16)) {
    let s = |i: usize| {
        let (a, b, c) = (r[i] as u16, r[i + 1] as u16, r[i + 2] as u16);
        (a | ((b & 0x0F) << 8), (b >> 4) | (c << 4))
    };
    (s(6), s(9))
}

/// Controles no modo Switch com os nomes do Xbox nos botões (GameSir): eles mandam o botão
/// pelo nome, não pela posição. O "A" de baixo chega como o A da Nintendo (que fica à direita),
/// então A↔B e X↔Y voltam para a posição de verdade.
fn by_label(b: Button) -> Button {
    match b {
        Button::East => Button::South,
        Button::South => Button::East,
        Button::North => Button::West,
        Button::West => Button::North,
        b => b,
    }
}

/// O que mudou entre dois relatórios: botões e eixos, já calibrados.
#[derive(Default)]
struct Decoder {
    buttons: [u8; 3],
    axes: [f32; 4],
    cal: [Cal; 2],
    /// GameSir no modo Switch: botões pelo nome do Xbox (ver `by_label`). Os analógicos seguem
    /// o Pro Controller (medido no God of War: para cima sai positivo, como no original)
    xbox_labels: bool,
    power: Option<Power>,
    /// O byte de carga não vale: o GameSir no modo Switch ligado por USB (receptor 2.4G
    /// "Zikway" ou cabo) manda sempre 0x91, "cheio e carregando", com qualquer carga.
    /// Melhor não mostrar nada do que mostrar 100% até o controle desligar sem bateria.
    no_power: bool,
}

/// Carga no byte 2 do relatório 0x30: nível de 0 a 8 nos 4 bits de cima (o último deles diz
/// "carregando"); nos de baixo, o bit 0 diz que há energia pelo cabo.
fn power(b: u8) -> Power {
    let level = (b >> 5).min(4);
    Power { pct: Some(level * 25), plugged: b & 0x10 != 0 || b & 0x01 != 0 }
}

impl Decoder {
    fn feed(&mut self, r: &[u8], out: &mut Vec<Event>) {
        // 0x30: estado completo; 0x21: resposta a subcomando, com o mesmo estado na frente
        if r.len() < 12 || !matches!(r[0], 0x30 | 0x21) {
            return;
        }
        let p = power(r[2]);
        if !self.no_power && self.power != Some(p) {
            self.power = Some(p);
            out.push(Event::Power(p));
        }
        for (byte, bit, b) in BUTTONS {
            let (old, new) = (self.buttons[byte - 3] & bit != 0, r[byte] & bit != 0);
            if old != new {
                out.push(Event::Button(self.button(b), new));
            }
        }
        self.buttons.copy_from_slice(&r[3..6]);
        let (l, rr) = sticks(r);
        let (lx, ly) = self.cal[0].apply(l);
        let (rx, ry) = self.cal[1].apply(rr);
        for (i, (axis, v)) in [(Axis::LeftStickX, lx), (Axis::LeftStickY, ly), (Axis::RightStickX, rx), (Axis::RightStickY, ry)]
            .into_iter()
            .enumerate()
        {
            if (v - self.axes[i]).abs() > 0.01 || (v == 0.0 && self.axes[i] != 0.0) {
                self.axes[i] = v;
                out.push(Event::Axis(axis, v));
            }
        }
    }

    fn button(&self, b: Button) -> Button {
        if self.xbox_labels {
            by_label(b)
        } else {
            b
        }
    }

    /// Solta tudo (controle sumiu).
    fn release(&mut self, out: &mut Vec<Event>) {
        for (byte, bit, b) in BUTTONS {
            if self.buttons[byte - 3] & bit != 0 {
                out.push(Event::Button(self.button(b), false));
            }
        }
        self.buttons = [0; 3];
        for (i, axis) in [Axis::LeftStickX, Axis::LeftStickY, Axis::RightStickX, Axis::RightStickY].into_iter().enumerate() {
            if self.axes[i] != 0.0 {
                out.push(Event::Axis(axis, 0.0));
            }
        }
        self.axes = [0.0; 4];
    }
}

#[cfg(target_os = "macos")]
mod switch {
    use super::{is_gamesir, Cal, Decoder, Event, NINTENDO, PRO_CONTROLLER};
    use std::time::{Duration, Instant};

    struct Pad {
        dev: hidapi::HidDevice,
        seq: u8,
    }

    impl Pad {
        /// Subcomando (relatório 0x01) com a vibração em repouso.
        fn subcommand(&mut self, id: u8, args: &[u8]) -> bool {
            let mut b = [0u8; 64];
            b[0] = 0x01;
            b[1] = self.seq;
            self.seq = (self.seq + 1) & 0x0F;
            b[2..10].copy_from_slice(&[0x00, 0x01, 0x40, 0x40, 0x00, 0x01, 0x40, 0x40]);
            b[10] = id;
            b[11..11 + args.len()].copy_from_slice(args);
            self.dev.write(&b).is_ok()
        }

        /// Lê `len` bytes da memória do controle (subcomando 0x10). As respostas chegam no
        /// meio dos relatórios de estado: espera a que bate com o endereço.
        fn read_spi(&mut self, addr: u32, len: u8) -> Option<Vec<u8>> {
            let a = addr.to_le_bytes();
            if !self.subcommand(0x10, &[a[0], a[1], a[2], a[3], len]) {
                return None;
            }
            let mut r = [0u8; 64];
            let t0 = Instant::now();
            while t0.elapsed() < Duration::from_millis(400) {
                let n = self.dev.read_timeout(&mut r, 50).ok()?;
                if n >= 20 + len as usize && r[0] == 0x21 && r[14] == 0x10 && r[15..19] == a {
                    return Some(r[20..20 + len as usize].to_vec());
                }
            }
            None
        }
    }

    /// O controle, seu nome, se os botões vêm pelo nome do Xbox e se a carga não vale. O GameSir no modo Switch
    /// se apresenta como Pro Controller, mas mantém a interface própria (página 0xFF7A), que
    /// o Pro Controller da Nintendo não tem. Pelo Bluetooth essa interface não aparece: vale o
    /// endereço (`known`).
    fn open(api: &mut hidapi::HidApi, known: &[String]) -> Option<(Pad, String, bool, bool)> {
        let _ = api.refresh_devices();
        let is_pro = |d: &hidapi::DeviceInfo| d.vendor_id() == NINTENDO && d.product_id() == PRO_CONTROLLER;
        let info = api.device_list().find(|d| is_pro(d) && d.usage_page() == 0x01)?;
        // a interface tem que ser deste controle: com um GameSir no USB e um Pro Controller no
        // Bluetooth, a de um não vale para o outro
        let bus = std::mem::discriminant(&info.bus_type());
        let own = api.device_list().any(|d| is_pro(d) && d.usage_page() == 0xFF7A && std::mem::discriminant(&d.bus_type()) == bus);
        let gamesir = is_gamesir(own, info.serial_number(), known);
        let name = if gamesir { "GameSir (modo Switch)".to_string() } else { info.product_string().unwrap_or("Pro Controller").to_string() };
        // GameSir pelo USB: a carga que ele manda é fixa (ver `Decoder::no_power`)
        let no_power = gamesir && matches!(info.bus_type(), hidapi::BusType::Usb);
        let dev = info.open_device(api).ok()?;
        Some((Pad { dev, seq: 0 }, name, gamesir, no_power))
    }

    fn calibrate(pad: &mut Pad) -> [Cal; 2] {
        let left = pad.read_spi(0x603D, 9).map(|d| Cal::left(&d)).filter(Cal::plausible);
        let right = pad.read_spi(0x6046, 9).map(|d| Cal::right(&d)).filter(Cal::plausible);
        if std::env::var_os("ARKAN_PAD_LOG").is_some() {
            eprintln!("pro controller: calibração esquerda {left:?}, direita {right:?}");
        }
        [left.unwrap_or_default(), right.unwrap_or_default()]
    }

    pub fn run(known: &[String], mut f: impl FnMut(Event)) {
        let mut api = match hidapi::HidApi::new() {
            Ok(a) => a,
            Err(_) => return,
        };
        // sem exclusividade: o hub e o jogo leem o mesmo controle ao mesmo tempo
        api.set_open_exclusive(false);
        let mut out = Vec::new();
        loop {
            let Some((mut pad, name, xbox_labels, no_power)) = open(&mut api, known) else {
                std::thread::sleep(Duration::from_secs(2));
                continue;
            };
            // modo de relatório completo (0x30), o único que este leitor entende
            pad.subcommand(0x03, &[0x30]);
            let mut dec = Decoder { cal: calibrate(&mut pad), xbox_labels, no_power, ..Decoder::default() };
            f(Event::Connected(name));
            let mut r = [0u8; 64];
            let mut quiet = Instant::now();
            loop {
                match pad.dev.read_timeout(&mut r, 500) {
                    Ok(0) => {
                        // o controle manda dezenas de relatórios por segundo: calado assim, sumiu
                        if quiet.elapsed() > Duration::from_secs(3) {
                            break;
                        }
                    }
                    Ok(n) => {
                        quiet = Instant::now();
                        dec.feed(&r[..n], &mut out);
                        for e in out.drain(..) {
                            f(e);
                        }
                    }
                    Err(_) => break,
                }
            }
            dec.release(&mut out);
            for e in out.drain(..) {
                f(e);
            }
            f(Event::Disconnected);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Relatório real do GameSir Nova Lite no modo Switch, com nada apertado.
    const IDLE: [u8; 13] = [0x30, 0x5a, 0x91, 0x00, 0x80, 0x00, 0x00, 0x08, 0x80, 0x00, 0x08, 0x80, 0x0c];

    #[test]
    fn gamesir_over_usb_has_no_power() {
        // o mesmo 0x91 fixo: com no_power, nada de "100% na tomada"
        let mut d = Decoder { no_power: true, ..Decoder::default() };
        let mut out = Vec::new();
        d.feed(&IDLE, &mut out);
        assert!(out.is_empty(), "{out:?}");
    }

    #[test]
    fn idle_report_is_quiet() {
        let mut d = Decoder::default();
        let mut out = Vec::new();
        d.feed(&IDLE, &mut out);
        // só a carga, que é dita uma vez
        assert_eq!(out, vec![Event::Power(Power { pct: Some(100), plugged: true })]);
        out.clear();
        d.feed(&IDLE, &mut out);
        assert!(out.is_empty(), "{out:?}");
        // o contador muda a cada relatório e não pode virar botão
        let mut next = IDLE;
        next[1] = 0xff;
        d.feed(&next, &mut out);
        assert!(out.is_empty(), "{out:?}");
    }

    #[test]
    fn buttons_and_sticks() {
        let mut d = Decoder::default();
        let mut out = Vec::new();
        let mut r = IDLE;
        r[3] = 0x08; // A
        r[5] = 0x02; // cima no direcional
        // analógico esquerdo todo para a direita e para cima
        let (x, y) = (0x800u16 + 0x600, 0x800u16 + 0x600);
        r[6] = (x & 0xFF) as u8;
        r[7] = ((x >> 8) & 0x0F) as u8 | ((y & 0x0F) << 4) as u8;
        r[8] = (y >> 4) as u8;
        d.feed(&r, &mut out);
        assert!(out.contains(&Event::Button(Button::East, true)));
        assert!(out.contains(&Event::Button(Button::DPadUp, true)));
        assert!(out.contains(&Event::Axis(Axis::LeftStickX, 1.0)));
        assert!(out.contains(&Event::Axis(Axis::LeftStickY, 1.0)));
        out.clear();
        d.feed(&IDLE, &mut out);
        assert!(out.contains(&Event::Button(Button::East, false)));
        assert!(out.contains(&Event::Axis(Axis::LeftStickX, 0.0)));
    }

    #[test]
    fn gamesir_buttons_follow_position() {
        // no GameSir, o "A" de baixo chega como o A da Nintendo: tem que sair como South
        let mut d = Decoder { xbox_labels: true, ..Decoder::default() };
        let mut out = Vec::new();
        let mut r = IDLE;
        r[3] = 0x08 | 0x01; // A e Y da Nintendo
        d.feed(&r, &mut out);
        out.retain(|e| !matches!(e, Event::Power(_)));
        assert_eq!(out, vec![Event::Button(Button::North, true), Event::Button(Button::South, true)]);
        // os analógicos não mudam: valor cru acima do centro é "para cima", como no Pro Controller
        out.clear();
        let mut r = IDLE;
        let y = 0x800u16 + 0x600;
        r[7] = (r[7] & 0x0F) | ((y & 0x0F) << 4) as u8;
        r[8] = (y >> 4) as u8;
        d.feed(&r, &mut out);
        assert!(out.contains(&Event::Axis(Axis::LeftStickY, 1.0)), "{out:?}");
    }

    #[test]
    fn gamesir_by_interface_or_address() {
        let known = vec!["aa-bb-cc-00-11-22".to_string()];
        // cabo ou receptor: a interface própria basta
        assert!(is_gamesir(true, None, &[]));
        // Bluetooth: só o endereço anotado
        assert!(is_gamesir(false, Some("AA:BB:CC:00:11:22"), &known));
        assert!(!is_gamesir(false, Some("AA:BB:CC:00:11:23"), &known));
        assert!(!is_gamesir(false, Some("AA:BB:CC:00:11:22"), &[]));
        // sem número de série, ou vazio, nunca casa
        assert!(!is_gamesir(false, None, &known));
        assert!(!is_gamesir(false, Some(""), &[String::new()]));
    }

    #[test]
    fn short_names() {
        assert_eq!(short_name("Xbox Wireless Controller"), "Xbox");
        assert_eq!(short_name("DualSense Wireless Controller"), "DualSense");
        assert_eq!(short_name("Wireless Controller"), "DualShock 4");
        assert_eq!(short_name("GameSir (modo Switch)"), "GameSir (modo Switch)");
        assert_eq!(short_name("8BitDo SN30 Pro Controller"), "8BitDo SN30 Pro");
        assert_eq!(short_name("Controller"), "Controller");
    }

    #[test]
    fn battery_nibble() {
        // nível 8 carregando, no cabo (o GameSir parado)
        assert_eq!(power(0x91), Power { pct: Some(100), plugged: true });
        // nível 4, na bateria
        assert_eq!(power(0x40), Power { pct: Some(50), plugged: false });
        // nível 2 carregando
        assert_eq!(power(0x30), Power { pct: Some(25), plugged: true });
    }

    #[test]
    fn factory_calibration_layout() {
        // acima 0x5A0/0x5B0, centro 0x7F0/0x810, abaixo 0x590/0x580 (esquerdo)
        let enc = |a: u16, b: u16| [(a & 0xFF) as u8, ((a >> 8) & 0x0F) as u8 | ((b & 0x0F) << 4) as u8, (b >> 4) as u8];
        let d: Vec<u8> = [enc(0x5A0, 0x5B0), enc(0x7F0, 0x810), enc(0x590, 0x580)].concat();
        let c = Cal::left(&d);
        assert_eq!(c, Cal { above: (0x5A0, 0x5B0), center: (0x7F0, 0x810), below: (0x590, 0x580) });
        assert!(c.plausible());
        assert!(!Cal::left(&[0xFF; 9]).plausible());
    }
}
