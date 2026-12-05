//! Sesja przez Bluetooth Classic SPP (port szeregowy przez Bluetooth).
//!
//! Stos Bluetooth (Bluedroid) startuje przy pierwszej sesji Bluetooth
//! i działa do restartu płytki. SPP pracuje w trybie VFS: po połączeniu
//! dostajemy deskryptor pliku, z którego czytamy i do którego piszemy.
//!
//! Tryby (pole `role` sesji):
//! - `client`: terminal łączy się z urządzeniem o podanym adresie,
//!   np. z modułem HC-05/HC-06 w urządzeniu z portem szeregowym;
//! - `server`: terminal jest widoczny jako port szeregowy o nazwie
//!   `device_name`, a łączy się z nim telefon albo komputer.
//!
//! SPP obsługujemy bezpośrednio przez API ESP-IDF, bez `EspSpp`:
//! `EspSpp::new` przekazuje do C strukturę konfiguracji bez `#[repr(C)]`.

use super::Transport;
use anyhow::{anyhow, bail, Context};
use esp_idf_svc::bt::gap::{DiscoveryMode, EspGap, GapEvent};
use esp_idf_svc::bt::{BdAddr, BtClassic, BtDriver, BtStatus};
use esp_idf_svc::hal::modem::BluetoothModem;
use esp_idf_svc::nvs::EspDefaultNvsPartition;
use esp_idf_svc::sys::{self, esp, esp_spp_cb_event_t, esp_spp_cb_param_t};
use session::{BluetoothRole, BluetoothSettings};
use std::fs::File;
use std::io::{ErrorKind, Read, Write};
use std::os::fd::FromRawFd;
use std::sync::mpsc::{channel, Receiver, RecvTimeoutError, Sender};
use std::sync::Mutex;
use std::time::{Duration, Instant};

type Driver = BtDriver<'static, BtClassic>;

/// Zdarzenia SPP przekazywane z wątku Bluedroid do wątku sesji.
enum Event {
    Init {
        ok: bool,
    },
    VfsRegistered {
        ok: bool,
    },
    Discovery {
        ok: bool,
        scn: Vec<u8>,
    },
    ServerStarted {
        ok: bool,
    },
    Open {
        ok: bool,
        handle: u32,
        fd: i32,
        addr: BdAddr,
    },
    Close {
        handle: u32,
    },
}

/// Odbiorca zdarzeń z wywołania zwrotnego SPP (jest tylko jeden stos).
static EVENTS: Mutex<Option<Sender<Event>>> = Mutex::new(None);

const SPP_SUCCESS: u32 = sys::esp_spp_status_t_ESP_SPP_SUCCESS;

unsafe extern "C" fn spp_callback(event: esp_spp_cb_event_t, param: *mut esp_spp_cb_param_t) {
    let Some(p) = param.as_ref() else { return };
    let ev = match event {
        sys::esp_spp_cb_event_t_ESP_SPP_INIT_EVT => Event::Init {
            ok: p.init.status == SPP_SUCCESS,
        },
        sys::esp_spp_cb_event_t_ESP_SPP_VFS_REGISTER_EVT => Event::VfsRegistered {
            ok: p.vfs_register.status == SPP_SUCCESS,
        },
        sys::esp_spp_cb_event_t_ESP_SPP_DISCOVERY_COMP_EVT => {
            let d = &p.disc_comp;
            let n = (d.scn_num as usize).min(d.scn.len());
            Event::Discovery {
                ok: d.status == SPP_SUCCESS,
                scn: d.scn[..n].to_vec(),
            }
        }
        sys::esp_spp_cb_event_t_ESP_SPP_START_EVT => Event::ServerStarted {
            ok: p.start.status == SPP_SUCCESS,
        },
        sys::esp_spp_cb_event_t_ESP_SPP_OPEN_EVT => Event::Open {
            ok: p.open.status == SPP_SUCCESS,
            handle: p.open.handle,
            fd: p.open.fd,
            addr: p.open.rem_bda.into(),
        },
        sys::esp_spp_cb_event_t_ESP_SPP_SRV_OPEN_EVT => Event::Open {
            ok: p.srv_open.status == SPP_SUCCESS,
            handle: p.srv_open.handle,
            fd: p.srv_open.fd,
            addr: p.srv_open.rem_bda.into(),
        },
        sys::esp_spp_cb_event_t_ESP_SPP_CLOSE_EVT => Event::Close {
            handle: p.close.handle,
        },
        _ => return,
    };
    if let Ok(guard) = EVENTS.lock() {
        if let Some(tx) = guard.as_ref() {
            let _ = tx.send(ev);
        }
    }
}

/// Uruchomiony stos Bluetooth z SPP.
pub struct BtStack {
    gap: EspGap<'static, BtClassic, &'static Driver>,
    events: Receiver<Event>,
}

impl BtStack {
    pub fn start(
        modem: BluetoothModem<'static>,
        nvs: Option<EspDefaultNvsPartition>,
    ) -> anyhow::Result<Self> {
        let (tx, events) = channel();
        *EVENTS.lock().unwrap() = Some(tx);

        // Sterownik żyje do restartu: GAP i SPP trzymają do niego referencję.
        let driver: &'static Driver = Box::leak(Box::new(
            BtDriver::new(modem, nvs).context("nie udało się uruchomić Bluetooth")?,
        ));
        let gap = EspGap::new(driver)?;
        gap.subscribe(|e| match e {
            GapEvent::AuthenticationCompleted {
                bd_addr,
                status,
                device_name,
            } => {
                if matches!(status, BtStatus::Success) {
                    log::info!("Bluetooth: sparowano z {device_name} ({bd_addr})");
                } else {
                    log::warn!("Bluetooth: parowanie z {bd_addr} nieudane");
                }
            }
            // Terminal nie ma jak pokazać i potwierdzić kodu: zgadzamy się
            // od razu (kod widać w logu i na drugim urządzeniu).
            #[cfg(esp_idf_bt_ssp_enabled)]
            GapEvent::PairingUserConfirmationRequest { bd_addr, number } => {
                log::info!("Bluetooth: parowanie z {bd_addr}, kod {number:06}");
                let mut raw: sys::esp_bd_addr_t = bd_addr.into();
                unsafe { sys::esp_bt_gap_ssp_confirm_reply(raw.as_mut_ptr(), true) };
            }
            _ => {}
        })?;
        // Bez SSP (opcja CONFIG_BT_SSP_ENABLED wyłączona w ESP-IDF) parowanie
        // idzie zawsze przez PIN ustawiany w sesji (domyślnie 1234).
        #[cfg(esp_idf_bt_ssp_enabled)]
        gap.set_ssp_io_cap(esp_idf_svc::bt::gap::IOCapabilities::None)?;
        #[cfg(not(esp_idf_bt_ssp_enabled))]
        log::info!("Bluetooth: parowanie tylko przez PIN (SSP wyłączone)");

        let cfg = sys::esp_spp_cfg_t {
            mode: sys::esp_spp_mode_t_ESP_SPP_MODE_VFS,
            enable_l2cap_ertm: true,
            tx_buffer_size: sys::ESP_SPP_MAX_TX_BUFFER_SIZE as _,
        };
        esp!(unsafe { sys::esp_spp_register_callback(Some(spp_callback)) })?;
        esp!(unsafe { sys::esp_spp_enhanced_init(&cfg) })?;
        let stack = BtStack { gap, events };
        match stack.wait(Duration::from_secs(5), |e| match e {
            Event::Init { ok } => Some(ok),
            _ => None,
        })? {
            true => {}
            false => bail!("nie udało się uruchomić SPP"),
        }
        esp!(unsafe { sys::esp_spp_vfs_register() })?;
        if !stack.wait(Duration::from_secs(5), |e| match e {
            Event::VfsRegistered { ok } => Some(ok),
            _ => None,
        })? {
            bail!("nie udało się zarejestrować SPP w VFS");
        }
        log::info!("Bluetooth uruchomiony");
        Ok(stack)
    }

    /// Czeka na zdarzenie, dla którego `pick` zwraca `Some`. Inne pomija.
    fn wait<T>(
        &self,
        timeout: Duration,
        mut pick: impl FnMut(Event) -> Option<T>,
    ) -> anyhow::Result<T> {
        let deadline = Instant::now() + timeout;
        loop {
            let left = deadline.saturating_duration_since(Instant::now());
            match self.events.recv_timeout(left) {
                Ok(e) => {
                    if let Some(v) = pick(e) {
                        return Ok(v);
                    }
                }
                Err(RecvTimeoutError::Timeout) => bail!("Bluetooth nie odpowiada (limit czasu)"),
                Err(RecvTimeoutError::Disconnected) => bail!("stos Bluetooth zatrzymany"),
            }
        }
    }

    fn drain(&self) {
        while self.events.try_recv().is_ok() {}
    }
}

enum State {
    /// Serwer czeka na połączenie.
    Listening,
    Connected {
        file: File,
        handle: u32,
        peer: BdAddr,
    },
    Closed,
}

pub struct BluetoothTransport<'a> {
    stack: &'a BtStack,
    role: BluetoothRole,
    name: String,
    state: State,
    /// Zmiana stanu do pokazania na ekranie terminala.
    status: Option<String>,
}

impl<'a> BluetoothTransport<'a> {
    pub fn open(stack: &'a BtStack, s: &BluetoothSettings) -> anyhow::Result<Self> {
        stack.drain();
        stack.gap.set_device_name(&s.device_name)?;
        // Stały PIN odpowiada automatycznie na żądania parowania legacy.
        stack.gap.set_pin(s.pin.as_deref().unwrap_or("1234"))?;
        let mut t = BluetoothTransport {
            stack,
            role: s.role,
            name: s.device_name.clone(),
            state: State::Closed,
            status: None,
        };
        match s.role {
            BluetoothRole::Client => {
                let text = s
                    .address
                    .as_deref()
                    .ok_or_else(|| anyhow!("brak adresu urządzenia"))?;
                let addr = parse_addr(text)?;
                t.connect(addr)?;
            }
            BluetoothRole::Server => {
                stack.gap.set_scan_mode(true, DiscoveryMode::Discoverable)?;
                let name = std::ffi::CString::new("ESPTerm")?;
                esp!(unsafe {
                    sys::esp_spp_start_srv(
                        sys::ESP_SPP_SEC_AUTHENTICATE as _,
                        sys::esp_spp_role_t_ESP_SPP_ROLE_SLAVE,
                        0,
                        name.as_ptr(),
                    )
                })?;
                if !stack.wait(Duration::from_secs(5), |e| match e {
                    Event::ServerStarted { ok } => Some(ok),
                    _ => None,
                })? {
                    bail!("nie udało się uruchomić serwera SPP");
                }
                log::info!("Bluetooth: czekam na połączenie jako „{}”", s.device_name);
                t.state = State::Listening;
            }
        }
        Ok(t)
    }

    fn connect(&mut self, addr: BdAddr) -> anyhow::Result<()> {
        let mut raw: sys::esp_bd_addr_t = addr.into();
        log::info!("Bluetooth: szukam usługi SPP na {addr}");
        esp!(unsafe { sys::esp_spp_start_discovery(raw.as_mut_ptr()) })?;
        let scn = self.stack.wait(Duration::from_secs(30), |e| match e {
            Event::Discovery { ok, scn } => Some((ok, scn)),
            _ => None,
        })?;
        let scn = match scn {
            (true, s) if !s.is_empty() => s[0],
            _ => bail!("urządzenie {addr} nie odpowiada albo nie ma usługi SPP"),
        };
        esp!(unsafe {
            sys::esp_spp_connect(
                sys::ESP_SPP_SEC_AUTHENTICATE as _,
                sys::esp_spp_role_t_ESP_SPP_ROLE_MASTER,
                scn,
                raw.as_mut_ptr(),
            )
        })?;
        let (ok, handle, fd, peer) = self.stack.wait(Duration::from_secs(30), |e| match e {
            Event::Open {
                ok,
                handle,
                fd,
                addr,
            } => Some((ok, handle, fd, addr)),
            _ => None,
        })?;
        if !ok || fd < 0 {
            bail!("nie udało się połączyć z {addr} (zły PIN?)");
        }
        self.set_connected(handle, fd, peer);
        Ok(())
    }

    fn set_connected(&mut self, handle: u32, fd: i32, peer: BdAddr) {
        unsafe {
            sys::fcntl(fd, sys::F_SETFL as i32, sys::O_NONBLOCK as i32);
        }
        log::info!("Bluetooth: połączono z {peer}");
        self.status = Some(format!("Połączono z {peer}"));
        // SAFETY: deskryptor z SPP należy odtąd tylko do tego pliku.
        let file = unsafe { File::from_raw_fd(fd) };
        self.state = State::Connected { file, handle, peer };
    }

    /// Obsługuje zdarzenia: połączenie przychodzące, rozłączenie.
    fn poll_events(&mut self) -> anyhow::Result<()> {
        while let Ok(e) = self.stack.events.try_recv() {
            let listening = matches!(self.state, State::Listening);
            let current = match &self.state {
                State::Connected { handle, peer, .. } => Some((*handle, *peer)),
                _ => None,
            };
            match e {
                Event::Open {
                    ok: true,
                    handle,
                    fd,
                    addr,
                } if listening && fd >= 0 => self.set_connected(handle, fd, addr),
                Event::Close { handle } if current.map(|c| c.0) == Some(handle) => {
                    let peer = current.map(|c| c.1).unwrap();
                    log::info!("Bluetooth: {peer} rozłączył się");
                    match self.role {
                        BluetoothRole::Server => {
                            // Serwer działa dalej i czeka na kolejne połączenie.
                            self.state = State::Listening;
                            self.status =
                                Some(format!("{peer} rozłączył się; czekam na połączenie"));
                        }
                        BluetoothRole::Client => {
                            self.state = State::Closed;
                            bail!("{peer} zakończył połączenie");
                        }
                    }
                }
                _ => {}
            }
        }
        Ok(())
    }
}

impl Transport for BluetoothTransport<'_> {
    fn read(&mut self, buf: &mut [u8], timeout_ms: u32) -> anyhow::Result<usize> {
        let deadline = Instant::now() + Duration::from_millis(timeout_ms as u64);
        loop {
            self.poll_events()?;
            if let State::Connected { file, .. } = &mut self.state {
                match file.read(buf) {
                    Ok(n) if n > 0 => return Ok(n),
                    Ok(_) => {}
                    Err(e) if e.kind() == ErrorKind::WouldBlock => {}
                    Err(e) => return Err(e).context("odczyt Bluetooth"),
                }
            }
            if Instant::now() >= deadline {
                return Ok(0);
            }
            std::thread::sleep(Duration::from_millis(1));
        }
    }

    fn write_all(&mut self, mut data: &[u8]) -> anyhow::Result<()> {
        self.poll_events()?;
        let State::Connected { file, .. } = &mut self.state else {
            // Nikt nie jest połączony: znaki z klawiatury przepadają.
            return Ok(());
        };
        let deadline = Instant::now() + Duration::from_secs(5);
        while !data.is_empty() {
            match file.write(data) {
                Ok(n) => data = &data[n..],
                Err(e) if e.kind() == ErrorKind::WouldBlock => {
                    if Instant::now() >= deadline {
                        bail!("łącze Bluetooth zablokowane");
                    }
                    std::thread::sleep(Duration::from_millis(2));
                }
                Err(e) => return Err(e).context("zapis Bluetooth"),
            }
        }
        Ok(())
    }

    fn describe(&self) -> String {
        match &self.state {
            State::Listening => format!("Bluetooth: czekam na połączenie jako „{}”", self.name),
            State::Connected { peer, .. } => format!("Bluetooth {peer}"),
            State::Closed => "Bluetooth (rozłączony)".into(),
        }
    }

    fn take_status(&mut self) -> Option<String> {
        self.status.take()
    }
}

impl Drop for BluetoothTransport<'_> {
    fn drop(&mut self) {
        if let State::Connected { handle, .. } = std::mem::replace(&mut self.state, State::Closed) {
            // Zamknięcie pliku (przy podmianie stanu) zwalnia deskryptor.
            unsafe { sys::esp_spp_disconnect(handle) };
        }
        if self.role == BluetoothRole::Server {
            unsafe { sys::esp_spp_stop_srv() };
            let _ = self
                .stack
                .gap
                .set_scan_mode(false, DiscoveryMode::NonDiscoverable);
        }
    }
}

/// Adres w postaci `98:D3:31:F5:12:34`.
fn parse_addr(s: &str) -> anyhow::Result<BdAddr> {
    let mut b = [0u8; 6];
    let mut parts = s.split([':', '-']);
    for byte in &mut b {
        let p = parts
            .next()
            .ok_or_else(|| anyhow!("niepoprawny adres Bluetooth: {s}"))?;
        *byte =
            u8::from_str_radix(p, 16).map_err(|_| anyhow!("niepoprawny adres Bluetooth: {s}"))?;
    }
    if parts.next().is_some() {
        bail!("niepoprawny adres Bluetooth: {s}");
    }
    Ok(BdAddr::from_bytes(b))
}
