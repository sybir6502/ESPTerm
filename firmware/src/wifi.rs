//! Wi-Fi w trybie stacji: łączy z pierwszą widoczną siecią z `config.toml`.
//!
//! Sterownik powstaje przy pierwszej sesji sieciowej i żyje do końca, a przed
//! każdą kolejną sesją sprawdzamy, czy połączenie nadal działa.

use std::ffi::CString;

use anyhow::{anyhow, bail, Context};
use esp_idf_svc::eventloop::EspSystemEventLoop;
use esp_idf_svc::hal::modem::WifiModem;
use esp_idf_svc::handle::RawHandle;
use esp_idf_svc::nvs::EspDefaultNvsPartition;
use esp_idf_svc::wifi::{AuthMethod, BlockingWifi, ClientConfiguration, Configuration, EspWifi};
use log::{info, warn};
use session::WifiNetwork;

pub struct Wifi {
    wifi: BlockingWifi<EspWifi<'static>>,
    networks: Vec<WifiNetwork>,
}

impl Wifi {
    pub fn start(
        modem: WifiModem<'static>,
        nvs: Option<EspDefaultNvsPartition>,
        networks: Vec<WifiNetwork>,
        hostname: &str,
    ) -> anyhow::Result<Self> {
        let sysloop = EspSystemEventLoop::take()?;
        let esp = EspWifi::new(modem, sysloop.clone(), nvs).context("sterownik Wi-Fi")?;
        let mut wifi = BlockingWifi::wrap(esp, sysloop)?;
        // Nazwa w DHCP (widoczna np. na liście klientów routera).
        if let Ok(name) = CString::new(hostname) {
            let netif = wifi.wifi().sta_netif().handle();
            // SAFETY: uchwyt należy do żyjącego EspNetif, napis jest kopiowany.
            let r = unsafe { esp_idf_svc::sys::esp_netif_set_hostname(netif, name.as_ptr()) };
            if r != 0 {
                warn!("Wi-Fi: nie ustawiono nazwy hosta ({r})");
            }
        }
        wifi.set_configuration(&Configuration::Client(ClientConfiguration::default()))?;
        wifi.start()?;
        // Bez oszczędzania energii: w trybie uśpienia radio budzi się co
        // ~0,3–0,4 s, więc echo znaków z SSH przychodzi z wyraźnym opóźnieniem.
        // Terminal jest zasilany z sieci. (Przy włączonym Bluetooth ESP-IDF
        // tego nie pozwala: wtedy zostaje uśpienie, stąd tylko ostrzeżenie.)
        // SAFETY: zwykłe wywołanie ESP-IDF po uruchomieniu Wi-Fi.
        let r = unsafe {
            esp_idf_svc::sys::esp_wifi_set_ps(esp_idf_svc::sys::wifi_ps_type_t_WIFI_PS_NONE)
        };
        if r != 0 {
            warn!("Wi-Fi: nie wyłączono oszczędzania energii ({r:#x}); możliwe opóźnienia");
        }
        Ok(Wifi { wifi, networks })
    }

    /// Zapewnia połączenie; `status` dostaje komunikaty do pokazania na ekranie.
    pub fn ensure_connected(&mut self, status: &mut dyn FnMut(&str)) -> anyhow::Result<()> {
        if self.wifi.is_connected().unwrap_or(false) {
            return Ok(());
        }
        if self.networks.is_empty() {
            bail!("brak sieci Wi-Fi: dopisz [[wifi]] ssid/password w config.toml na karcie");
        }
        status("Wi-Fi: szukam sieci…");
        let seen = self.wifi.scan().unwrap_or_else(|e| {
            warn!("Wi-Fi: skanowanie nieudane ({e})");
            Vec::new()
        });
        // Najpierw znane sieci, które widać (w kolejności z config.toml),
        // potem pozostałe (np. ukryte SSID).
        // Kopia listy: try_network() potrzebuje &mut self.
        let mut order: Vec<WifiNetwork> = self
            .networks
            .iter()
            .filter(|n| seen.iter().any(|ap| ap.ssid.as_str() == n.ssid))
            .cloned()
            .collect();
        for n in &self.networks {
            if !order.iter().any(|o| o.ssid == n.ssid) {
                order.push(n.clone());
            }
        }
        let mut last_err = None;
        for net in &order {
            status(&format!("Wi-Fi: łączę z „{}”…", net.ssid));
            match self.try_network(net, &seen) {
                Ok(ip) => {
                    info!("Wi-Fi: {} — {ip}", net.ssid);
                    status(&format!("Wi-Fi: „{}”, adres {ip}", net.ssid));
                    return Ok(());
                }
                Err(e) => {
                    warn!("Wi-Fi: {}: {e:#}", net.ssid);
                    let _ = self.wifi.disconnect();
                    last_err = Some(anyhow!("„{}”: {e:#}", net.ssid));
                }
            }
        }
        Err(last_err
            .unwrap_or_else(|| anyhow!("brak sieci"))
            .context("Wi-Fi"))
    }

    fn try_network(
        &mut self,
        net: &WifiNetwork,
        seen: &[esp_idf_svc::wifi::AccessPointInfo],
    ) -> anyhow::Result<std::net::Ipv4Addr> {
        let password = net.password.clone().unwrap_or_default();
        let auth_method = match seen.iter().find(|ap| ap.ssid.as_str() == net.ssid) {
            Some(ap) => ap.auth_method.unwrap_or(AuthMethod::WPA2Personal),
            None if password.is_empty() => AuthMethod::None,
            None => AuthMethod::WPA2Personal,
        };
        let conf = ClientConfiguration {
            ssid: net
                .ssid
                .as_str()
                .try_into()
                .map_err(|_| anyhow!("SSID dłuższy niż 32 znaki"))?,
            password: password
                .as_str()
                .try_into()
                .map_err(|_| anyhow!("hasło dłuższe niż 64 znaki"))?,
            auth_method,
            ..Default::default()
        };
        self.wifi.set_configuration(&Configuration::Client(conf))?;
        self.wifi
            .connect()
            .context("brak połączenia (złe hasło?)")?;
        self.wifi.wait_netif_up().context("brak adresu z DHCP")?;
        Ok(self.wifi.wifi().sta_netif().get_ip_info()?.ip)
    }

    /// Nowa lista sieci (po zmianie ustawień); obowiązuje od następnego łączenia.
    pub fn set_networks(&mut self, networks: Vec<WifiNetwork>) {
        self.networks = networks;
    }
}
