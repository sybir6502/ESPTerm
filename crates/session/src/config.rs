//! Ustawienia ogólne urządzenia (`config.toml`).

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum KeyboardLayout {
    /// US z polskimi znakami pod prawym Alt (Polski programisty).
    #[default]
    PlProgrammer,
    Us,
    De,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WifiNetwork {
    pub ssid: String,
    /// Hasło sieci. Brak oznacza sieć otwartą.
    #[serde(default)]
    pub password: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    pub keyboard: KeyboardLayout,
    /// Identyfikator sesji uruchamianej po starcie (nazwa pliku bez `.toml`).
    pub autostart: Option<String>,
    /// Nazwa urządzenia w sieci (DHCP).
    pub hostname: String,
    /// Znane sieci Wi-Fi, próbowane po kolei.
    pub wifi: Vec<WifiNetwork>,
}

impl Default for Config {
    fn default() -> Self {
        Config {
            keyboard: KeyboardLayout::default(),
            autostart: None,
            hostname: "vga32term".into(),
            wifi: Vec::new(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_config() {
        let c: Config = toml::from_str(
            r#"
            keyboard = "pl-programmer"
            autostart = "router"
            [[wifi]]
            ssid = "Dom"
            password = "tajne"
            [[wifi]]
            ssid = "Gosc"
            "#,
        )
        .unwrap();
        assert_eq!(c.wifi.len(), 2);
        assert_eq!(c.wifi[1].password, None);
        assert_eq!(c.hostname, "vga32term");
    }
}
