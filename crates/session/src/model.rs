//! Model danych sesji.

use serde::{Deserialize, Serialize};
use term_core::{BackspaceKey, Encoding, EnterKey};

/// Standardowe prędkości do wyboru w menu. Można też wpisać dowolną inną.
pub const STANDARD_BAUD_RATES: [u32; 15] = [
    110, 300, 600, 1200, 2400, 4800, 9600, 19200, 38400, 57600, 115200, 230400, 460800, 921600,
    1_500_000,
];

/// Zakres prędkości, który ESP32 obsłuży sprzętowo i stabilnie.
pub const BAUD_RANGE: core::ops::RangeInclusive<u32> = 50..=5_000_000;

/// Predefiniowana sesja.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Session {
    /// Nazwa wyświetlana w menu.
    pub name: String,
    #[serde(default)]
    pub terminal: TerminalSettings,
    pub transport: Transport,
}

/// Rodzaj połączenia i jego parametry.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum Transport {
    Serial(SerialSettings),
    Bluetooth(BluetoothSettings),
    Telnet(TelnetSettings),
    Ssh(SshSettings),
}

impl Transport {
    pub fn kind_name(&self) -> &'static str {
        match self {
            Transport::Serial(_) => "serial",
            Transport::Bluetooth(_) => "bluetooth",
            Transport::Telnet(_) => "telnet",
            Transport::Ssh(_) => "ssh",
        }
    }

    /// Czy sesja potrzebuje Wi-Fi.
    pub fn needs_wifi(&self) -> bool {
        matches!(self, Transport::Telnet(_) | Transport::Ssh(_))
    }
}

// ---------------------------------------------------------------- terminal

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct TerminalSettings {
    pub encoding: Encoding,
    /// Wartość zmiennej TERM przekazywanej przez SSH/telnet.
    pub term_type: String,
    /// Lokalne echo dla urządzeń, które nie odsyłają znaków.
    pub local_echo: bool,
    /// Odebrany LF działa jak CR+LF.
    pub implicit_cr: bool,
    pub enter: EnterKey,
    pub backspace: BackspaceKey,
    /// Liczba wierszy historii przewijania (w PSRAM).
    pub scrollback: u16,
}

impl Default for TerminalSettings {
    fn default() -> Self {
        TerminalSettings {
            encoding: Encoding::Utf8,
            term_type: "xterm".into(),
            local_echo: false,
            implicit_cr: false,
            enter: EnterKey::Cr,
            backspace: BackspaceKey::Del,
            scrollback: 1000,
        }
    }
}

// ---------------------------------------------------------------- serial

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "u8", into = "u8")]
pub enum DataBits {
    Five,
    Six,
    Seven,
    Eight,
}

impl TryFrom<u8> for DataBits {
    type Error = String;
    fn try_from(v: u8) -> Result<Self, String> {
        Ok(match v {
            5 => DataBits::Five,
            6 => DataBits::Six,
            7 => DataBits::Seven,
            8 => DataBits::Eight,
            _ => return Err(format!("liczba bitów danych musi być 5–8, jest {v}")),
        })
    }
}

impl From<DataBits> for u8 {
    fn from(d: DataBits) -> u8 {
        match d {
            DataBits::Five => 5,
            DataBits::Six => 6,
            DataBits::Seven => 7,
            DataBits::Eight => 8,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Parity {
    #[default]
    None,
    Even,
    Odd,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum StopBits {
    #[default]
    #[serde(rename = "1")]
    One,
    #[serde(rename = "1.5")]
    OneAndHalf,
    #[serde(rename = "2")]
    Two,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum FlowControl {
    #[default]
    None,
    /// Sprzętowa (RTS/CTS). Wymaga wolnych pinów, zob. `firmware/src/board.rs`.
    RtsCts,
    /// Programowa (XON/XOFF).
    XonXoff,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct SerialSettings {
    pub baud: u32,
    pub data_bits: DataBits,
    pub parity: Parity,
    pub stop_bits: StopBits,
    pub flow: FlowControl,
}

impl Default for SerialSettings {
    fn default() -> Self {
        SerialSettings {
            baud: 115200,
            data_bits: DataBits::Eight,
            parity: Parity::None,
            stop_bits: StopBits::One,
            flow: FlowControl::None,
        }
    }
}

impl SerialSettings {
    /// Zapis w stylu „115200 8N1”.
    pub fn summary(&self) -> String {
        let p = match self.parity {
            Parity::None => 'N',
            Parity::Even => 'E',
            Parity::Odd => 'O',
        };
        let s = match self.stop_bits {
            StopBits::One => "1",
            StopBits::OneAndHalf => "1.5",
            StopBits::Two => "2",
        };
        format!("{} {}{}{}", self.baud, u8::from(self.data_bits), p, s)
    }
}

// ---------------------------------------------------------------- bluetooth

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum BluetoothRole {
    /// Terminal łączy się z urządzeniem (np. moduł HC-05 w urządzeniu).
    #[default]
    Client,
    /// Terminal jest widoczny jako port szeregowy dla innego urządzenia.
    Server,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct BluetoothSettings {
    pub role: BluetoothRole,
    /// Adres urządzenia docelowego w trybie klienta, np. `98:D3:31:F5:12:34`.
    pub address: Option<String>,
    /// Nazwa widoczna dla innych urządzeń w trybie serwera.
    pub device_name: String,
    /// PIN do parowania (urządzenia legacy, np. HC-05: `1234`).
    pub pin: Option<String>,
}

impl Default for BluetoothSettings {
    fn default() -> Self {
        BluetoothSettings {
            role: BluetoothRole::Client,
            address: None,
            device_name: "VGA32-Term".into(),
            pin: None,
        }
    }
}

// ---------------------------------------------------------------- sieć

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TelnetSettings {
    pub host: String,
    #[serde(default = "default_telnet_port")]
    pub port: u16,
}

fn default_telnet_port() -> u16 {
    23
}
fn default_ssh_port() -> u16 {
    22
}
fn default_keepalive() -> u16 {
    60
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SshSettings {
    pub host: String,
    #[serde(default = "default_ssh_port")]
    pub port: u16,
    pub user: String,
    #[serde(default)]
    pub auth: SshAuth,
    /// Odcisk klucza serwera (`SHA256:...`), zapamiętywany przy pierwszym
    /// połączeniu (TOFU). Zmiana klucza blokuje połączenie.
    #[serde(default)]
    pub host_key: Option<String>,
    /// Co ile sekund wysyłać keepalive (0 = wyłączone).
    #[serde(default = "default_keepalive")]
    pub keepalive_secs: u16,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "method", rename_all = "lowercase")]
pub enum SshAuth {
    /// Hasło wpisywane przy każdym połączeniu (nic nie jest zapisywane na karcie).
    #[default]
    Password,
    /// Klucz prywatny z katalogu `keys/` na karcie SD.
    Key { file: String },
}

// ---------------------------------------------------------------- walidacja

/// Błąd walidacji: pole i opis do pokazania w menu.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ValidationError {
    pub field: &'static str,
    pub message: String,
}

impl core::fmt::Display for ValidationError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        write!(f, "{}: {}", self.field, self.message)
    }
}

impl Session {
    /// Sprawdza sesję i zwraca listę wszystkich błędów (pusta = poprawna).
    pub fn validate(&self) -> Vec<ValidationError> {
        let mut errs = Vec::new();
        let mut err = |field, message: String| errs.push(ValidationError { field, message });

        if self.name.trim().is_empty() {
            err("name", "nazwa nie może być pusta".into());
        }
        if self.name.chars().count() > 40 {
            err("name", "nazwa może mieć najwyżej 40 znaków".into());
        }
        if self.terminal.term_type.is_empty() || !self.terminal.term_type.is_ascii() {
            err(
                "terminal.term_type",
                "TERM musi być niepustym tekstem ASCII".into(),
            );
        }

        match &self.transport {
            Transport::Serial(s) => {
                if !BAUD_RANGE.contains(&s.baud) {
                    err(
                        "transport.baud",
                        format!("prędkość poza zakresem {BAUD_RANGE:?}"),
                    );
                }
                if s.data_bits == DataBits::Five && s.stop_bits == StopBits::Two {
                    err(
                        "transport.stop_bits",
                        "przy 5 bitach danych użyj 1.5 bitu stopu".into(),
                    );
                }
                if s.stop_bits == StopBits::OneAndHalf && s.data_bits != DataBits::Five {
                    err(
                        "transport.stop_bits",
                        "1.5 bitu stopu tylko przy 5 bitach danych".into(),
                    );
                }
            }
            Transport::Bluetooth(b) => {
                match (&b.role, &b.address) {
                    (BluetoothRole::Client, None) => err(
                        "transport.address",
                        "tryb klienta wymaga adresu urządzenia".into(),
                    ),
                    (_, Some(a)) if !is_bt_address(a) => err(
                        "transport.address",
                        format!("niepoprawny adres Bluetooth: {a}"),
                    ),
                    _ => {}
                }
                if let Some(pin) = &b.pin {
                    if pin.is_empty() || pin.len() > 16 || !pin.chars().all(|c| c.is_ascii_digit())
                    {
                        err("transport.pin", "PIN to 1–16 cyfr".into());
                    }
                }
            }
            Transport::Telnet(t) => {
                if !is_host(&t.host) {
                    err("transport.host", "niepoprawna nazwa hosta".into());
                }
                if t.port == 0 {
                    err("transport.port", "port musi być większy od 0".into());
                }
            }
            Transport::Ssh(s) => {
                if !is_host(&s.host) {
                    err("transport.host", "niepoprawna nazwa hosta".into());
                }
                if s.port == 0 {
                    err("transport.port", "port musi być większy od 0".into());
                }
                if s.user.trim().is_empty() {
                    err("transport.user", "podaj nazwę użytkownika".into());
                }
                if let SshAuth::Key { file } = &s.auth {
                    if file.is_empty() || file.contains(['/', '\\']) || file.starts_with('.') {
                        err(
                            "transport.auth.file",
                            "podaj nazwę pliku z katalogu keys/".into(),
                        );
                    }
                }
            }
        }
        errs
    }

    pub fn to_toml(&self) -> Result<String, toml::ser::Error> {
        toml::to_string_pretty(self)
    }

    pub fn from_toml(s: &str) -> Result<Self, toml::de::Error> {
        toml::from_str(s)
    }
}

fn is_bt_address(a: &str) -> bool {
    let parts: Vec<&str> = a.split(':').collect();
    parts.len() == 6
        && parts
            .iter()
            .all(|p| p.len() == 2 && p.chars().all(|c| c.is_ascii_hexdigit()))
}

fn is_host(h: &str) -> bool {
    !h.is_empty()
        && h.len() <= 253
        && h.chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | ':' | '_'))
}

#[cfg(test)]
mod tests {
    use super::*;
    use term_core::Codepage;

    #[test]
    fn parse_serial_session_with_defaults() {
        let s = Session::from_toml(
            r#"
            name = "Router Cisco"
            [transport]
            kind = "serial"
            baud = 9600
            "#,
        )
        .unwrap();
        let Transport::Serial(ser) = &s.transport else {
            panic!()
        };
        assert_eq!(ser.summary(), "9600 8N1");
        assert_eq!(s.terminal, TerminalSettings::default());
        assert!(s.validate().is_empty());
    }

    #[test]
    fn full_ssh_session_roundtrip() {
        let s = Session {
            name: "Serwer".into(),
            terminal: TerminalSettings {
                encoding: Encoding::Legacy(Codepage::Iso8859_2),
                ..Default::default()
            },
            transport: Transport::Ssh(SshSettings {
                host: "192.168.1.10".into(),
                port: 2222,
                user: "admin".into(),
                auth: SshAuth::Key {
                    file: "id_ed25519".into(),
                },
                host_key: Some("SHA256:abc".into()),
                keepalive_secs: 30,
            }),
        };
        let text = s.to_toml().unwrap();
        assert!(
            text.contains("encoding = { legacy = \"iso-8859-2\" }")
                || text.contains("[terminal.encoding]"),
            "{text}"
        );
        assert_eq!(Session::from_toml(&text).unwrap(), s);
    }

    #[test]
    fn all_transports_roundtrip() {
        for transport in [
            Transport::Serial(SerialSettings {
                data_bits: DataBits::Seven,
                parity: Parity::Even,
                stop_bits: StopBits::Two,
                flow: FlowControl::XonXoff,
                ..Default::default()
            }),
            Transport::Bluetooth(BluetoothSettings {
                address: Some("98:D3:31:F5:12:34".into()),
                pin: Some("1234".into()),
                ..Default::default()
            }),
            Transport::Telnet(TelnetSettings {
                host: "bbs.example.org".into(),
                port: 23,
            }),
        ] {
            let s = Session {
                name: "x".into(),
                terminal: Default::default(),
                transport,
            };
            let back = Session::from_toml(&s.to_toml().unwrap()).unwrap();
            assert_eq!(back, s);
            assert!(s.validate().is_empty(), "{:?}", s.validate());
        }
    }

    #[test]
    fn validation_reports_problems() {
        let s = Session {
            name: " ".into(),
            terminal: Default::default(),
            transport: Transport::Bluetooth(BluetoothSettings {
                address: Some("zz:00".into()),
                pin: Some("12a".into()),
                ..Default::default()
            }),
        };
        let fields: Vec<_> = s.validate().iter().map(|e| e.field).collect();
        assert_eq!(fields, ["name", "transport.address", "transport.pin"]);

        let bad = Session::from_toml("name='a'\n[transport]\nkind='serial'\ndata_bits=9\n");
        assert!(bad.unwrap_err().to_string().contains("5–8"));
    }
}
