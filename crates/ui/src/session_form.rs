//! Formularz edycji sesji: nazwa, łącze i jego parametry, ustawienia terminala.

use crate::form::{Form, Row, RowKind};
use session::{
    BluetoothRole, BluetoothSettings, DataBits, FlowControl, Parity, SerialSettings, Session,
    SshAuth, SshSettings, StopBits, TelnetSettings, Transport, BAUD_RANGE, STANDARD_BAUD_RATES,
};
use term_core::{BackspaceKey, Codepage, Encoding, EnterKey};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Field {
    Name,
    Kind,
    // UART
    Baud,
    DataBits,
    Parity,
    StopBits,
    Flow,
    // Bluetooth
    Role,
    Address,
    DeviceName,
    Pin,
    // Sieć
    Host,
    Port,
    User,
    Auth,
    KeyFile,
    Keepalive,
    HostKey,
    // Terminal
    Encoding,
    TermType,
    LocalEcho,
    ImplicitCr,
    Enter,
    Backspace,
    Scrollback,
    // Nagłówki
    HeadLink,
    HeadTerminal,
}

const KINDS: [&str; 4] = ["serial", "bluetooth", "ssh", "telnet"];
const ENCODINGS: [Encoding; 6] = [
    Encoding::Utf8,
    Encoding::Legacy(Codepage::Cp852),
    Encoding::Legacy(Codepage::Iso8859_2),
    Encoding::Legacy(Codepage::Cp437),
    Encoding::Legacy(Codepage::Iso8859_1),
    Encoding::Legacy(Codepage::Ascii),
];
const TERM_TYPES: [&str; 6] = ["xterm", "xterm-256color", "vt100", "vt220", "linux", "ansi"];
const SCROLLBACK: [u16; 6] = [0, 200, 500, 1000, 2000, 5000];
const SCROLLBACK_MAX: u16 = 10_000;
const KEEPALIVE: [u16; 6] = [0, 15, 30, 60, 120, 300];

pub struct SessionForm {
    pub session: Session,
    /// Poprzednie ustawienia łączy, żeby przełączanie rodzaju ich nie gubiło.
    stash: Vec<Transport>,
    new: bool,
}

impl SessionForm {
    /// `new` = tworzenie nowej sesji (tylko do tytułu).
    pub fn new(session: Session, new: bool) -> Self {
        SessionForm {
            session,
            stash: Vec::new(),
            new,
        }
    }

    /// Szablon nowej sesji.
    pub fn blank() -> Session {
        Session {
            name: "Nowa sesja".into(),
            terminal: Default::default(),
            transport: Transport::Serial(SerialSettings::default()),
        }
    }

    pub fn into_session(self) -> Session {
        self.session
    }

    fn switch_kind(&mut self, forward: bool) {
        let cur = self.session.transport.kind_name();
        let i = KINDS.iter().position(|k| *k == cur).unwrap_or(0);
        let next = KINDS[step(i, KINDS.len(), forward)];
        let old = std::mem::replace(&mut self.session.transport, default_transport(next));
        self.stash.retain(|t| t.kind_name() != old.kind_name());
        self.stash.push(old);
        if let Some(pos) = self.stash.iter().position(|t| t.kind_name() == next) {
            self.session.transport = self.stash.remove(pos);
        }
    }
}

fn default_transport(kind: &str) -> Transport {
    match kind {
        "bluetooth" => Transport::Bluetooth(BluetoothSettings::default()),
        "ssh" => Transport::Ssh(SshSettings {
            host: String::new(),
            port: 22,
            user: String::new(),
            auth: SshAuth::Password,
            host_key: None,
            keepalive_secs: 60,
        }),
        "telnet" => Transport::Telnet(TelnetSettings {
            host: String::new(),
            port: 23,
        }),
        _ => Transport::Serial(SerialSettings::default()),
    }
}

fn step(i: usize, n: usize, forward: bool) -> usize {
    if forward {
        (i + 1) % n
    } else {
        (i + n - 1) % n
    }
}

/// Następny/poprzedni element listy (bieżący może na niej nie być).
fn cycle_list<T: PartialEq + Copy + PartialOrd>(list: &[T], cur: T, forward: bool) -> T {
    match list.iter().position(|v| *v == cur) {
        Some(i) => list[step(i, list.len(), forward)],
        None if forward => list.iter().copied().find(|v| *v > cur).unwrap_or(list[0]),
        None => list
            .iter()
            .rev()
            .copied()
            .find(|v| *v < cur)
            .unwrap_or(list[list.len() - 1]),
    }
}

fn yes_no(b: bool) -> &'static str {
    if b {
        "tak"
    } else {
        "nie"
    }
}

pub fn encoding_name(e: Encoding) -> &'static str {
    match e {
        Encoding::Utf8 => "UTF-8",
        Encoding::Legacy(Codepage::Cp852) => "CP852 (DOS, polskie)",
        Encoding::Legacy(Codepage::Iso8859_2) => "ISO-8859-2 (Latin-2)",
        Encoding::Legacy(Codepage::Cp437) => "CP437 (DOS, ramki)",
        Encoding::Legacy(Codepage::Iso8859_1) => "ISO-8859-1 (Latin-1)",
        Encoding::Legacy(Codepage::Ascii) => "ASCII (7 bitów)",
    }
}

fn parse_num<T: std::str::FromStr>(text: &str, what: &str) -> Result<T, String> {
    text.parse().map_err(|_| format!("{what}: wpisz liczbę"))
}

impl Form for SessionForm {
    type Id = Field;

    fn title(&self) -> String {
        if self.new {
            "Nowa sesja".into()
        } else {
            format!("Edycja sesji: {}", self.session.name)
        }
    }

    fn rows(&self) -> Vec<Row<Field>> {
        use RowKind::*;
        let s = &self.session;
        let text = Text { masked: false };
        let mut r = vec![
            Row::new(Field::Name, "Nazwa", &s.name, text).hint("Nazwa w menu (do 40 znaków)"),
            Row::new(Field::HeadLink, "Łącze", "", Header),
            Row::new(Field::Kind, "Rodzaj", kind_label(&s.transport), Choice)
                .hint("UART (gniazdo myszy), Bluetooth SPP, SSH albo telnet przez Wi-Fi"),
        ];
        match &s.transport {
            Transport::Serial(u) => {
                let parity = match u.parity {
                    Parity::None => "brak (N)",
                    Parity::Even => "parzysta (E)",
                    Parity::Odd => "nieparzysta (O)",
                };
                let stop = match u.stop_bits {
                    StopBits::One => "1",
                    StopBits::OneAndHalf => "1,5",
                    StopBits::Two => "2",
                };
                let flow = match u.flow {
                    FlowControl::None => "brak",
                    FlowControl::RtsCts => "sprzętowa RTS/CTS",
                    FlowControl::XonXoff => "programowa XON/XOFF",
                };
                r.extend([
                    Row::new(Field::Baud, "Prędkość [bit/s]", u.baud.to_string(), Number)
                        .hint("←→ typowe prędkości; Enter albo cyfry: dowolna wartość 50–5000000"),
                    Row::new(
                        Field::DataBits,
                        "Bity danych",
                        u8::from(u.data_bits).to_string(),
                        Choice,
                    ),
                    Row::new(Field::Parity, "Parzystość", parity, Choice),
                    Row::new(Field::StopBits, "Bity stopu", stop, Choice)
                        .hint("1,5 bitu stopu tylko przy 5 bitach danych"),
                    Row::new(Field::Flow, "Kontrola przepływu", flow, Choice)
                        .hint("RTS/CTS wymaga dodatkowych przewodów"),
                ]);
            }
            Transport::Bluetooth(b) => {
                let role = match b.role {
                    BluetoothRole::Client => "klient (łączę się z urządzeniem)",
                    BluetoothRole::Server => "serwer (czekam na telefon/PC)",
                };
                r.push(Row::new(Field::Role, "Tryb", role, Choice));
                if b.role == BluetoothRole::Client {
                    r.push(
                        Row::new(
                            Field::Address,
                            "Adres urządzenia",
                            b.address.clone().unwrap_or_default(),
                            text,
                        )
                        .hint("Np. 98:D3:31:F5:12:34 (adres modułu HC-05)"),
                    );
                }
                r.push(
                    Row::new(Field::DeviceName, "Nazwa ESPTerm", &b.device_name, text)
                        .hint("Nazwa widoczna dla innych urządzeń"),
                );
                r.push(
                    Row::new(Field::Pin, "PIN", b.pin.clone().unwrap_or_default(), text)
                        .hint("PIN parowania (puste = 1234)"),
                );
            }
            Transport::Ssh(x) => {
                r.extend([
                    Row::new(Field::Host, "Serwer", &x.host, text)
                        .hint("Adres IP albo nazwa, np. 192.168.0.10"),
                    Row::new(Field::Port, "Port", x.port.to_string(), Number),
                    Row::new(Field::User, "Użytkownik", &x.user, text),
                ]);
                let auth = match &x.auth {
                    SshAuth::Password => "hasło (pytanie przy połączeniu)",
                    SshAuth::Key { .. } => "klucz z karty (katalog keys/)",
                };
                r.push(Row::new(Field::Auth, "Logowanie", auth, Choice));
                if let SshAuth::Key { file } = &x.auth {
                    r.push(
                        Row::new(Field::KeyFile, "Plik klucza", file, text)
                            .hint("Nazwa pliku w vga32term/keys/, format OpenSSH, bez hasła"),
                    );
                }
                let ka = if x.keepalive_secs == 0 {
                    "wyłączone".to_string()
                } else {
                    x.keepalive_secs.to_string()
                };
                r.push(
                    Row::new(Field::Keepalive, "Podtrzymanie [s]", ka, Number)
                        .hint("Co ile sekund ciszy wysłać pakiet podtrzymujący (0 = wcale)"),
                );
                r.push(
                    Row::new(
                        Field::HostKey,
                        "Klucz serwera",
                        x.host_key
                            .clone()
                            .unwrap_or_else(|| "(zapamiętam przy połączeniu)".into()),
                        text,
                    )
                    .hint("Del czyści (po reinstalacji serwera)"),
                );
            }
            Transport::Telnet(t) => {
                r.extend([
                    Row::new(Field::Host, "Serwer", &t.host, text),
                    Row::new(Field::Port, "Port", t.port.to_string(), Number),
                ]);
            }
        }

        let t = &s.terminal;
        let enter = match t.enter {
            EnterKey::Cr => "CR",
            EnterKey::CrLf => "CR+LF",
            EnterKey::Lf => "LF",
        };
        let bs = match t.backspace {
            BackspaceKey::Del => "DEL (0x7F)",
            BackspaceKey::Bs => "BS (0x08, ^H)",
        };
        r.extend([
            Row::new(Field::HeadTerminal, "Terminal", "", Header),
            Row::new(
                Field::Encoding,
                "Kodowanie znaków",
                encoding_name(t.encoding),
                Choice,
            )
            .hint("Starsze systemy z polskimi znakami: CP852 albo ISO-8859-2"),
            Row::new(Field::TermType, "Typ terminala (TERM)", &t.term_type, text)
                .hint("←→ typowe wartości; przekazywany przez SSH i telnet"),
            Row::new(
                Field::LocalEcho,
                "Lokalne echo",
                yes_no(t.local_echo),
                Choice,
            )
            .hint("Włącz, jeśli urządzenie nie odsyła wpisywanych znaków"),
            Row::new(
                Field::ImplicitCr,
                "LF jako CR+LF",
                yes_no(t.implicit_cr),
                Choice,
            )
            .hint("Włącz, jeśli tekst „schodkuje” w prawo"),
            Row::new(Field::Enter, "Enter wysyła", enter, Choice),
            Row::new(Field::Backspace, "Backspace wysyła", bs, Choice),
            Row::new(
                Field::Scrollback,
                "Historia [wiersze]",
                t.scrollback.to_string(),
                Number,
            )
            .hint("Shift+PgUp/PgDn przewija historię (do 10000)"),
        ]);
        r
    }

    fn cycle(&mut self, id: Field, fwd: bool) {
        let s = &mut self.session;
        match id {
            Field::Kind => return self.switch_kind(fwd),
            Field::Encoding => {
                s.terminal.encoding =
                    ENCODINGS[step(pos(&ENCODINGS, s.terminal.encoding), ENCODINGS.len(), fwd)]
            }
            Field::TermType => {
                let i = TERM_TYPES.iter().position(|t| *t == s.terminal.term_type);
                let n = match i {
                    Some(i) => step(i, TERM_TYPES.len(), fwd),
                    None => 0,
                };
                s.terminal.term_type = TERM_TYPES[n].into();
            }
            Field::LocalEcho => s.terminal.local_echo ^= true,
            Field::ImplicitCr => s.terminal.implicit_cr ^= true,
            Field::Enter => {
                const L: [EnterKey; 3] = [EnterKey::Cr, EnterKey::CrLf, EnterKey::Lf];
                s.terminal.enter = L[step(pos(&L, s.terminal.enter), 3, fwd)];
            }
            Field::Backspace => {
                s.terminal.backspace = match s.terminal.backspace {
                    BackspaceKey::Del => BackspaceKey::Bs,
                    BackspaceKey::Bs => BackspaceKey::Del,
                }
            }
            Field::Scrollback => {
                s.terminal.scrollback = cycle_list(&SCROLLBACK, s.terminal.scrollback, fwd)
            }
            _ => {}
        }
        match (&mut s.transport, id) {
            (Transport::Serial(u), Field::Baud) => {
                u.baud = cycle_list(&STANDARD_BAUD_RATES, u.baud, fwd)
            }
            (Transport::Serial(u), Field::DataBits) => {
                const L: [DataBits; 4] = [
                    DataBits::Five,
                    DataBits::Six,
                    DataBits::Seven,
                    DataBits::Eight,
                ];
                u.data_bits = L[step(pos(&L, u.data_bits), 4, fwd)];
                // Bity stopu dopasowane do bitów danych, żeby zapis się udał.
                match (u.data_bits, u.stop_bits) {
                    (DataBits::Five, StopBits::Two) => u.stop_bits = StopBits::OneAndHalf,
                    (d, StopBits::OneAndHalf) if d != DataBits::Five => u.stop_bits = StopBits::One,
                    _ => {}
                }
            }
            (Transport::Serial(u), Field::Parity) => {
                const L: [Parity; 3] = [Parity::None, Parity::Even, Parity::Odd];
                u.parity = L[step(pos(&L, u.parity), 3, fwd)];
            }
            (Transport::Serial(u), Field::StopBits) => {
                u.stop_bits = if u.data_bits == DataBits::Five {
                    match u.stop_bits {
                        StopBits::One => StopBits::OneAndHalf,
                        _ => StopBits::One,
                    }
                } else {
                    match u.stop_bits {
                        StopBits::One => StopBits::Two,
                        _ => StopBits::One,
                    }
                }
            }
            (Transport::Serial(u), Field::Flow) => {
                const L: [FlowControl; 3] =
                    [FlowControl::None, FlowControl::RtsCts, FlowControl::XonXoff];
                u.flow = L[step(pos(&L, u.flow), 3, fwd)];
            }
            (Transport::Bluetooth(b), Field::Role) => {
                b.role = match b.role {
                    BluetoothRole::Client => BluetoothRole::Server,
                    BluetoothRole::Server => BluetoothRole::Client,
                }
            }
            (Transport::Ssh(x), Field::Auth) => {
                x.auth = match x.auth {
                    SshAuth::Password => SshAuth::Key {
                        file: "id_ed25519".into(),
                    },
                    SshAuth::Key { .. } => SshAuth::Password,
                }
            }
            (Transport::Ssh(x), Field::Keepalive) => {
                x.keepalive_secs = cycle_list(&KEEPALIVE, x.keepalive_secs, fwd)
            }
            (Transport::Ssh(x), Field::Port) => {
                x.port = if fwd {
                    x.port.saturating_add(1)
                } else {
                    x.port.saturating_sub(1).max(1)
                }
            }
            (Transport::Telnet(t), Field::Port) => {
                t.port = if fwd {
                    t.port.saturating_add(1)
                } else {
                    t.port.saturating_sub(1).max(1)
                }
            }
            _ => {}
        }
    }

    fn set(&mut self, id: Field, text: &str) -> Result<(), String> {
        let s = &mut self.session;
        let opt = |t: &str| (!t.is_empty()).then(|| t.to_string());
        match id {
            Field::Name => {
                if text.is_empty() {
                    return Err("nazwa nie może być pusta".into());
                }
                s.name = text.into();
                return Ok(());
            }
            Field::TermType => {
                if text.is_empty() || !text.is_ascii() {
                    return Err("TERM: tylko znaki ASCII, np. xterm".into());
                }
                s.terminal.term_type = text.into();
                return Ok(());
            }
            Field::Scrollback => {
                let v: u16 = parse_num(text, "historia")?;
                if v > SCROLLBACK_MAX {
                    return Err(format!("historia: najwyżej {SCROLLBACK_MAX} wierszy"));
                }
                s.terminal.scrollback = v;
                return Ok(());
            }
            _ => {}
        }
        match (&mut s.transport, id) {
            (Transport::Serial(u), Field::Baud) => {
                let v: u32 = parse_num(text, "prędkość")?;
                if !BAUD_RANGE.contains(&v) {
                    return Err(format!(
                        "prędkość: od {} do {}",
                        BAUD_RANGE.start(),
                        BAUD_RANGE.end()
                    ));
                }
                u.baud = v;
            }
            (Transport::Bluetooth(b), Field::Address) => {
                b.address = opt(&text.to_ascii_uppercase().replace('-', ":"))
            }
            (Transport::Bluetooth(b), Field::DeviceName) => {
                if text.is_empty() {
                    return Err("nazwa nie może być pusta".into());
                }
                b.device_name = text.into()
            }
            (Transport::Bluetooth(b), Field::Pin) => b.pin = opt(text),
            (Transport::Ssh(x), Field::Host) => x.host = text.into(),
            (Transport::Telnet(t), Field::Host) => t.host = text.into(),
            (Transport::Ssh(x), Field::Port) => x.port = parse_port(text)?,
            (Transport::Telnet(t), Field::Port) => t.port = parse_port(text)?,
            (Transport::Ssh(x), Field::User) => x.user = text.into(),
            (Transport::Ssh(x), Field::KeyFile) => x.auth = SshAuth::Key { file: text.into() },
            (Transport::Ssh(x), Field::Keepalive) => {
                x.keepalive_secs = if text == "wyłączone" {
                    0
                } else {
                    parse_num(text, "podtrzymanie")?
                }
            }
            (Transport::Ssh(x), Field::HostKey) => {
                if text.is_empty() {
                    x.host_key = None
                } else if text.starts_with("SHA256:") {
                    x.host_key = Some(text.into())
                } else if text.starts_with('(') {
                    // Bez zmian (edycja napisu zastępczego).
                } else {
                    return Err("odcisk klucza zaczyna się od SHA256:".into());
                }
            }
            _ => return Err("tego pola nie da się wpisać, użyj ←→".into()),
        }
        Ok(())
    }

    fn check(&self) -> Vec<(Option<Field>, String)> {
        self.session
            .validate()
            .into_iter()
            .map(|e| {
                let field = match e.field {
                    "name" => Some(Field::Name),
                    "terminal.term_type" => Some(Field::TermType),
                    "transport.baud" => Some(Field::Baud),
                    "transport.stop_bits" => Some(Field::StopBits),
                    "transport.address" => Some(Field::Address),
                    "transport.pin" => Some(Field::Pin),
                    "transport.host" => Some(Field::Host),
                    "transport.port" => Some(Field::Port),
                    "transport.user" => Some(Field::User),
                    "transport.auth.file" => Some(Field::KeyFile),
                    _ => None,
                };
                (field, e.message)
            })
            .collect()
    }
}

fn parse_port(text: &str) -> Result<u16, String> {
    match text.parse::<u16>() {
        Ok(p) if p > 0 => Ok(p),
        _ => Err("port: liczba 1–65535".into()),
    }
}

fn pos<T: PartialEq>(list: &[T], v: T) -> usize {
    list.iter().position(|x| *x == v).unwrap_or(0)
}

fn kind_label(t: &Transport) -> &'static str {
    match t {
        Transport::Serial(_) => "UART (port szeregowy)",
        Transport::Bluetooth(_) => "Bluetooth SPP",
        Transport::Ssh(_) => "SSH (Wi-Fi)",
        Transport::Telnet(_) => "telnet (Wi-Fi)",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::form::{Editor, EditorAction};
    use term_core::{Key, Terminal};

    fn editor() -> Editor<SessionForm> {
        Editor::new(SessionForm::new(SessionForm::blank(), true))
    }

    fn go_to(e: &mut Editor<SessionForm>, f: Field) {
        e.key(Key::Home);
        for _ in 0..40 {
            if e.selected_id() == Some(f) {
                return;
            }
            e.key(Key::Down);
        }
        panic!("brak pola {f:?}");
    }

    fn typ(e: &mut Editor<SessionForm>, text: &str) {
        for c in text.chars() {
            e.key(Key::Char(c));
        }
    }

    fn serial(e: &Editor<SessionForm>) -> &SerialSettings {
        match &e.form.session.transport {
            Transport::Serial(s) => s,
            _ => panic!(),
        }
    }

    #[test]
    fn baud_from_list_and_typed() {
        let mut e = editor();
        go_to(&mut e, Field::Baud);
        e.key(Key::Left);
        assert_eq!(serial(&e).baud, 57600);
        e.key(Key::Right);
        e.key(Key::Right);
        assert_eq!(serial(&e).baud, 230400);
        // wpisanie dowolnej wartości
        typ(&mut e, "250000");
        e.key(Key::Enter);
        assert_eq!(serial(&e).baud, 250000);
        // z niestandardowej wartości strzałka idzie do najbliższej typowej
        e.key(Key::Right);
        assert_eq!(serial(&e).baud, 460800);
        // zła wartość nie przechodzi
        e.key(Key::Enter);
        e.key(Key::Backspace);
        typ(&mut e, "x");
        e.key(Key::Enter);
        assert_eq!(serial(&e).baud, 460800);
        e.key(Key::Escape);
        assert_eq!(serial(&e).baud, 460800);
    }

    #[test]
    fn serial_parameters() {
        let mut e = editor();
        go_to(&mut e, Field::Parity);
        e.key(Key::Enter);
        go_to(&mut e, Field::DataBits);
        e.key(Key::Left);
        assert_eq!(serial(&e).summary(), "115200 7E1");
        go_to(&mut e, Field::StopBits);
        e.key(Key::Right);
        assert_eq!(serial(&e).summary(), "115200 7E2");
        // 5 bitów: 2 bity stopu same zmieniają się na 1,5
        go_to(&mut e, Field::DataBits);
        e.key(Key::Left);
        e.key(Key::Left);
        assert_eq!(serial(&e).summary(), "115200 5E1.5");
        assert_eq!(e.key(Key::F(2)), EditorAction::Save);
    }

    #[test]
    fn switching_kind_keeps_settings() {
        let mut e = editor();
        go_to(&mut e, Field::Baud);
        e.key(Key::Left); // 57600
        go_to(&mut e, Field::Kind);
        e.key(Key::Right); // bluetooth
        e.key(Key::Right); // ssh
        assert!(matches!(e.form.session.transport, Transport::Ssh(_)));
        go_to(&mut e, Field::Host);
        typ(&mut e, "192.168.0.10");
        e.key(Key::Down);
        e.key(Key::Down); // user
        typ(&mut e, "tom");
        e.key(Key::Enter);
        go_to(&mut e, Field::Kind);
        e.key(Key::Left);
        e.key(Key::Left); // z powrotem UART
        assert_eq!(serial(&e).baud, 57600);
        e.key(Key::Right);
        e.key(Key::Right); // znowu SSH: dane zostały
        let Transport::Ssh(x) = &e.form.session.transport else {
            panic!()
        };
        assert_eq!((x.host.as_str(), x.user.as_str()), ("192.168.0.10", "tom"));
        assert_eq!(e.key(Key::F(2)), EditorAction::Save);
    }

    #[test]
    fn save_with_errors_jumps_to_field() {
        let mut e = editor();
        go_to(&mut e, Field::Kind);
        e.key(Key::Right);
        e.key(Key::Right); // SSH bez hosta i użytkownika
        assert_eq!(e.key(Key::F(2)), EditorAction::None);
        assert_eq!(e.selected_id(), Some(Field::Host));
        let mut t = Terminal::new(80, 30, 0);
        e.draw(&mut t);
        let text: String = (0..30)
            .map(|r| t.view_line(r).iter().map(|c| c.ch).collect::<String>() + "\n")
            .collect();
        assert!(text.contains("niepoprawna nazwa hosta"), "{text}");
    }

    #[test]
    fn escape_asks_about_unsaved_changes() {
        let mut e = editor();
        assert_eq!(
            Editor::new(SessionForm::new(SessionForm::blank(), true)).key(Key::Escape),
            EditorAction::Cancel
        );
        go_to(&mut e, Field::LocalEcho);
        e.key(Key::Enter);
        assert!(e.form.session.terminal.local_echo);
        assert_eq!(e.key(Key::Escape), EditorAction::None);
        assert_eq!(e.key(Key::Char('x')), EditorAction::None); // wróć do edycji
        assert_eq!(e.key(Key::Escape), EditorAction::None);
        assert_eq!(e.key(Key::Char('n')), EditorAction::Cancel);
        e.key(Key::Escape);
        assert_eq!(e.key(Key::Char('t')), EditorAction::Save);
    }

    #[test]
    fn ssh_key_file_and_host_key() {
        let mut s = SessionForm::blank();
        s.transport = Transport::Ssh(SshSettings {
            host: "srv".into(),
            port: 22,
            user: "tom".into(),
            auth: SshAuth::Password,
            host_key: Some("SHA256:abc".into()),
            keepalive_secs: 60,
        });
        let mut e = Editor::new(SessionForm::new(s, false));
        go_to(&mut e, Field::Auth);
        e.key(Key::Enter);
        go_to(&mut e, Field::KeyFile);
        e.key(Key::Enter);
        for _ in 0..20 {
            e.key(Key::Backspace);
        }
        typ(&mut e, "id_rsa");
        e.key(Key::Enter);
        go_to(&mut e, Field::HostKey);
        e.key(Key::Delete);
        let Transport::Ssh(x) = &e.form.session.transport else {
            panic!()
        };
        assert_eq!(
            x.auth,
            SshAuth::Key {
                file: "id_rsa".into()
            }
        );
        assert_eq!(x.host_key, None);
    }

    #[test]
    fn draws_all_fields() {
        let mut e = editor();
        let mut t = Terminal::new(80, 30, 0);
        e.draw(&mut t);
        let lines: Vec<String> = (0..30)
            .map(|r| t.view_line(r).iter().map(|c| c.ch).collect())
            .collect();
        assert!(lines[0].contains("Nowa sesja"));
        let text = lines.join("\n");
        for s in [
            "Prędkość [bit/s]",
            "115200",
            "Kodowanie znaków",
            "F2 zapisz",
        ] {
            assert!(text.contains(s), "brak {s}:\n{text}");
        }
        assert!(lines.iter().all(|l| l.chars().count() == 80));
    }
}
