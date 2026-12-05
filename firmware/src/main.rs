//! Smart terminal na TTGO VGA32 v1.4.
//!
//! Karta SD → menu wyboru sesji → łącze (UART, Bluetooth, SSH) → emulator
//! terminala → monitor VGA; klawiatura PS/2. F12 wraca do menu. Konsola USB
//! działa równolegle jako dodatkowe wejście (i jako ekran zastępczy, gdy VGA
//! się nie uruchomi).

mod board;
mod display;
mod input;
mod sd;
mod transport;
mod wifi;

use display::{Display, LogDisplay, VgaDisplay};
use esp_idf_svc::hal::peripherals::Peripherals;
use input::{ConsoleInput, Ps2Input};
use log::{error, info, warn};
use session::{
    Config, KeyboardLayout, SerialSettings, Session, SshAuth, SshSettings, Store,
    Transport as TransportCfg,
};
use term_core::{Key, KeyEncoder, Mods, Terminal};
use transport::bluetooth::{BluetoothTransport, BtStack};
use transport::ssh::{Credentials, SshTransport};
use transport::{serial::SerialTransport, Transport};
use wifi::Wifi;

/// Tryb obrazu: 80×30 znaków.
const TIMING: vga::Timing = vga::timing::VGA_640X480_60;

/// Wejście i wyjście użytkownika, wspólne dla kolejnych sesji.
struct Ui {
    display: Box<dyn Display>,
    keyboard: Option<Ps2Input>,
    console: ConsoleInput,
}

fn main() -> anyhow::Result<()> {
    esp_idf_svc::sys::link_patches();
    esp_idf_svc::log::EspLogger::initialize_default();
    info!("ESPTerm {}", env!("CARGO_PKG_VERSION"));

    let p = Peripherals::take()?;
    let pins = p.pins;

    // Obraz jak najwcześniej, żeby było widać komunikaty.
    let display: Box<dyn Display> = match VgaDisplay::start(TIMING) {
        Ok(d) => Box::new(d),
        Err(e) => {
            error!("{e:#}; obraz na konsoli USB");
            Box::new(LogDisplay::new())
        }
    };

    // Piny muszą się zgadzać z board.rs (SD_CLK, SD_MOSI, SD_MISO, SD_CS).
    let sd_card = match sd::mount(p.spi3, pins.gpio14, pins.gpio12, pins.gpio2, pins.gpio13) {
        Ok(m) => Some(m),
        Err(e) => {
            warn!("brak karty SD ({e:#}); używam sesji domyślnej");
            None
        }
    };
    let have_sd = sd_card.is_some();
    let mut config = load_config(have_sd);

    let keyboard = match Ps2Input::start(layout(config.keyboard)) {
        Ok(k) => Some(k),
        Err(e) => {
            error!("{e:#}");
            None
        }
    };
    let mut ui = Ui {
        display,
        keyboard,
        console: ConsoleInput::new(),
    };

    // Bluetooth i Wi-Fi startują dopiero przy pierwszej sesji, która ich
    // potrzebuje: stosy zajmują sporo RAM, a sesja szeregowa ich nie używa.
    // Radio jest wspólne; ESP32 przełącza je między Wi-Fi i Bluetooth.
    let (wifi_modem, bt_modem) = p.modem.split();
    let (mut wifi_modem, mut bt_modem) = (Some(wifi_modem), Some(bt_modem));
    let mut bt: Option<BtStack> = None;
    let mut net: Option<Wifi> = None;
    // NVS: klucze sparowanych urządzeń Bluetooth i kalibracja radia Wi-Fi.
    let nvs = esp_idf_svc::nvs::EspDefaultNvsPartition::take()
        .map_err(|e| warn!("brak NVS ({e}); parowanie nie zostanie zapamiętane"))
        .ok();

    // UART2 na pinach SERIAL_TX/SERIAL_RX z board.rs (gniazdo PS/2 myszy).
    let mut uart = p.uart2;
    let (mut tx, mut rx) = (pins.gpio26, pins.gpio27);

    // Menu wyboru sesji; autostart (z odliczaniem) tylko po włączeniu.
    let mut autostart = config.autostart.clone();
    let mut message: Option<String> = None;
    let mut last: Option<String> = None;
    loop {
        let sessions = load_sessions(have_sd);
        let action = choose_session(
            &mut ui,
            &sessions,
            autostart.take(),
            message.take(),
            last.as_deref(),
            have_sd,
        );
        let index = match action {
            ui::Action::Start(i) => i,
            ui::Action::None => continue,
            ui::Action::New
            | ui::Action::Edit(_)
            | ui::Action::Delete(_)
            | ui::Action::Settings
                if !have_sd =>
            {
                message = Some("Zmiany wymagają karty SD (zapis w vga32term/)".into());
                continue;
            }
            ui::Action::New => {
                if let Some(id) = edit_session(&mut ui, None, ui::SessionForm::blank()) {
                    last = Some(id);
                }
                continue;
            }
            ui::Action::Edit(i) => {
                let (id, session) = &sessions[i];
                let Ok(session) = session else { continue };
                // Sesja wbudowana jest szablonem: zapis tworzy nowy plik.
                let (id, session) = if id.is_empty() {
                    let mut s = session.clone();
                    s.name = "Nowa sesja UART".into();
                    (None, s)
                } else {
                    (Some(id.as_str()), session.clone())
                };
                if let Some(id) = edit_session(&mut ui, id, session) {
                    last = Some(id);
                }
                continue;
            }
            ui::Action::Delete(i) => {
                let (id, s) = &sessions[i];
                let name = s.as_ref().map_or(id.as_str(), |s| s.name.as_str());
                message = Some(match Store::new(sd::CONFIG_DIR).delete_session(id) {
                    Ok(()) => format!("Usunięto sesję „{name}”"),
                    Err(e) => format!("Nie usunięto „{name}”: {e}"),
                });
                continue;
            }
            ui::Action::Settings => {
                let names = sessions
                    .iter()
                    .filter(|(id, _)| !id.is_empty())
                    .filter_map(|(id, s)| s.as_ref().ok().map(|s| (id.clone(), s.name.clone())))
                    .collect();
                if let Some(c) = edit_config(&mut ui, config.clone(), names) {
                    if let Some(kb) = ui.keyboard.as_mut() {
                        kb.set_layout(layout(c.keyboard));
                    }
                    if let Some(w) = net.as_mut() {
                        w.set_networks(c.wifi.clone());
                    }
                    config = c;
                    message = Some("Zapisano ustawienia".into());
                }
                continue;
            }
        };
        let (id, session) = &sessions[index];
        let Ok(session) = session else { continue };
        last = Some(id.clone());
        info!("sesja: {} ({id})", session.name);

        let mut term = new_terminal(session);
        notice(&mut term, &format!("Otwieram łącze: {}", session.name));
        ui.display.render(&mut term);
        let result = match &session.transport {
            // SAFETY: sterownik UART z poprzedniej sesji został już zwolniony
            // (nie przez mem::forget), więc peryferia można pożyczyć ponownie.
            TransportCfg::Serial(s) => SerialTransport::open(
                unsafe { uart.reborrow() },
                unsafe { tx.reborrow() },
                unsafe { rx.reborrow() },
                s,
            )
            .and_then(|mut link| run_session(session, &mut term, &mut link, &mut ui)),
            TransportCfg::Bluetooth(s) => start_bluetooth(&mut bt, &mut bt_modem, &nvs)
                .and_then(|stack| BluetoothTransport::open(stack, s))
                .and_then(|mut link| run_session(session, &mut term, &mut link, &mut ui)),
            TransportCfg::Ssh(s) => {
                let network = Net {
                    wifi: &mut net,
                    modem: &mut wifi_modem,
                    nvs: &nvs,
                    config: &config,
                };
                open_ssh(id, session, s, network, have_sd, &mut term, &mut ui)
                    .and_then(|mut link| run_session(session, &mut term, &mut link, &mut ui))
            }
            other => Err(anyhow::anyhow!(
                "łącze {} jeszcze nieobsługiwane",
                other.kind_name()
            )),
        };
        if let Err(e) = result {
            error!("sesja zakończona błędem: {e:#}");
            message = Some(format!("{}: {e:#}", session.name));
        }
    }
}

/// Czy firmware umie już otworzyć takie łącze.
fn supported(t: &TransportCfg) -> bool {
    matches!(
        t,
        TransportCfg::Serial(_) | TransportCfg::Bluetooth(_) | TransportCfg::Ssh(_)
    )
}

/// Pokazuje menu i czeka, aż użytkownik (albo autostart) wybierze sesję.
/// Zwraca indeks w `sessions`; wybrana sesja zawsze jest poprawna.
fn choose_session(
    ui: &mut Ui,
    sessions: &[(String, Result<Session, String>)],
    autostart: Option<String>,
    message: Option<String>,
    last: Option<&str>,
    have_sd: bool,
) -> ui::Action {
    use std::time::{Duration, Instant};
    let entries = sessions
        .iter()
        .map(|(id, s)| {
            let mut e = match s {
                Ok(s) => ui::Entry::new(
                    s,
                    (!supported(&s.transport)).then(|| {
                        format!("łącze {} jeszcze nieobsługiwane", s.transport.kind_name())
                    }),
                ),
                Err(e) => ui::Entry::broken(id, e.clone()),
            };
            // Pusty identyfikator: sesja wbudowana (nie ma pliku na karcie).
            e.fixed = id.is_empty();
            e
        })
        .collect();
    let mut menu = ui::Menu::new(format!("ESPTerm {}", env!("CARGO_PKG_VERSION")), entries);
    if !have_sd {
        menu.set_info(Some(
            "Brak karty SD: dostępna tylko sesja wbudowana.".into(),
        ));
    }
    if let Some(i) = last.and_then(|l| sessions.iter().position(|(id, _)| id == l)) {
        menu.select(i);
    }
    menu.set_message(message);
    if let Some(a) = autostart {
        match sessions.iter().position(|(id, _)| *id == a) {
            Some(i) => menu.start_countdown(i, 5),
            None => menu.set_message(Some(format!("autostart: nie ma sesji „{a}”"))),
        }
    }

    let mut term = Terminal::new(TIMING.cols(), TIMING.rows(), 0);
    let mut console = ui::ConsoleKeys::new();
    let mut pressed = Vec::new();
    let mut next_tick = Instant::now() + Duration::from_secs(1);
    loop {
        poll_keys(ui, &mut console, &mut pressed);
        for key in pressed.drain(..) {
            match menu.key(key) {
                ui::Action::None => {}
                action => return action,
            }
        }
        if Instant::now() >= next_tick {
            next_tick += Duration::from_secs(1);
            if let a @ ui::Action::Start(_) = menu.tick_second() {
                return a;
            }
        }
        if menu.take_dirty() {
            menu.draw(&mut term);
        }
        ui.display.render(&mut term);
        std::thread::sleep(Duration::from_millis(10));
    }
}

/// Klawisze z PS/2 i konsoli USB (bez modyfikatorów).
fn poll_keys(ui: &mut Ui, console: &mut ui::ConsoleKeys, out: &mut Vec<Key>) {
    let mut keys = Vec::new();
    if let Some(kb) = ui.keyboard.as_mut() {
        kb.poll(&mut keys);
    }
    out.extend(keys.iter().map(|k| k.key));
    let mut bytes = Vec::new();
    ui.console.poll(&mut bytes);
    out.extend(bytes.iter().filter_map(|&b| console.push(b)));
}

/// Pętla edytora formularza. `save` zapisuje wynik; błąd zostaje na ekranie
/// i edycja trwa dalej. Zwraca `true` po zapisie, `false` po rezygnacji.
fn run_editor<F: ui::Form>(
    ui: &mut Ui,
    editor: &mut ui::Editor<F>,
    mut save: impl FnMut(&F) -> Result<(), String>,
) -> bool {
    use std::time::Duration;
    let mut term = Terminal::new(TIMING.cols(), TIMING.rows(), 0);
    let mut console = ui::ConsoleKeys::new();
    let mut pressed = Vec::new();
    loop {
        poll_keys(ui, &mut console, &mut pressed);
        for key in pressed.drain(..) {
            match editor.key(key) {
                ui::EditorAction::None => {}
                ui::EditorAction::Cancel => return false,
                ui::EditorAction::Save => match save(&editor.form) {
                    Ok(()) => return true,
                    Err(e) => editor.set_message(Some(e)),
                },
            }
        }
        if editor.take_dirty() {
            editor.draw(&mut term);
        }
        ui.display.render(&mut term);
        std::thread::sleep(Duration::from_millis(10));
    }
}

/// Edycja (albo tworzenie, gdy `id = None`) sesji. Zwraca identyfikator
/// zapisanej sesji.
fn edit_session(ui: &mut Ui, id: Option<&str>, session: Session) -> Option<String> {
    let store = Store::new(sd::CONFIG_DIR);
    let mut editor = ui::Editor::new(ui::SessionForm::new(session, id.is_none()));
    let mut saved = None;
    run_editor(ui, &mut editor, |f| {
        let new_id = store
            .save_session(id, &f.session)
            .map_err(|e| format!("Nie zapisano: {e}"))?;
        info!("zapisano sesję {new_id}");
        saved = Some(new_id);
        Ok(())
    });
    saved
}

/// Edycja `config.toml`. Zwraca zapisaną konfigurację.
fn edit_config(ui: &mut Ui, config: Config, sessions: Vec<(String, String)>) -> Option<Config> {
    let store = Store::new(sd::CONFIG_DIR);
    let mut editor = ui::Editor::new(ui::ConfigForm::new(config, sessions));
    let mut saved = None;
    run_editor(ui, &mut editor, |f| {
        let c = f.result();
        store
            .save_config(&c)
            .map_err(|e| format!("Nie zapisano: {e}"))?;
        saved = Some(c);
        Ok(())
    });
    saved
}

/// Uruchamia stos Bluetooth przy pierwszym użyciu.
fn start_bluetooth<'a>(
    bt: &'a mut Option<BtStack>,
    modem: &mut Option<esp_idf_svc::hal::modem::BluetoothModem<'static>>,
    nvs: &Option<esp_idf_svc::nvs::EspDefaultNvsPartition>,
) -> anyhow::Result<&'a BtStack> {
    if bt.is_none() {
        let modem = modem
            .take()
            .ok_or_else(|| anyhow::anyhow!("Bluetooth nie uruchomił się wcześniej"))?;
        *bt = Some(BtStack::start(modem, nvs.clone())?);
    }
    Ok(bt.as_ref().unwrap())
}

/// Stan sieci przekazywany do sesji SSH.
struct Net<'a> {
    wifi: &'a mut Option<Wifi>,
    modem: &'a mut Option<esp_idf_svc::hal::modem::WifiModem<'static>>,
    nvs: &'a Option<esp_idf_svc::nvs::EspDefaultNvsPartition>,
    config: &'a Config,
}

/// Wi-Fi → hasło (jeśli trzeba) → TCP → SSH. Nowy klucz serwera zapisuje
/// w pliku sesji (TOFU).
fn open_ssh(
    id: &str,
    session: &Session,
    s: &SshSettings,
    net: Net,
    have_sd: bool,
    term: &mut Terminal,
    ui: &mut Ui,
) -> anyhow::Result<SshTransport> {
    use anyhow::anyhow;
    let store = have_sd.then(|| Store::new(sd::CONFIG_DIR));
    // Klucz najpierw: błąd w pliku widać od razu, bez czekania na sieć.
    let key = match &store {
        Some(store) => transport::ssh::load_key(store, &s.auth)?,
        None if matches!(s.auth, SshAuth::Key { .. }) => {
            return Err(anyhow!("logowanie kluczem wymaga karty SD"))
        }
        None => None,
    };

    if net.wifi.is_none() {
        let modem = net
            .modem
            .take()
            .ok_or_else(|| anyhow!("Wi-Fi nie uruchomiło się wcześniej; zrestartuj urządzenie"))?;
        notice(term, "Wi-Fi: uruchamiam…");
        ui.display.render(term);
        *net.wifi = Some(Wifi::start(
            modem,
            net.nvs.clone(),
            net.config.wifi.clone(),
            &net.config.hostname,
        )?);
    }
    let wifi = net.wifi.as_mut().unwrap();
    wifi.ensure_connected(&mut |t: &str| {
        notice(term, t);
        ui.display.render(term);
    })?;

    let credentials = match key {
        Some(k) => Credentials::Key(k),
        None => {
            let prompt = format!("Hasło dla {}@{}: ", s.user, s.host);
            match ask_password(ui, term, &prompt) {
                Some(p) => Credentials::Password(p),
                None => return Err(anyhow!("anulowano logowanie")),
            }
        }
    };
    let t = &session.terminal;
    let mut link = SshTransport::open(
        s,
        &t.term_type,
        TIMING.cols() as u32,
        TIMING.rows() as u32,
        credentials,
        &mut |text: &str| {
            notice(term, text);
            ui.display.render(term);
        },
    )?;

    if let Some(fp) = link.new_host_key() {
        let mut updated = session.clone();
        if let TransportCfg::Ssh(x) = &mut updated.transport {
            x.host_key = Some(fp.clone());
        }
        let saved = match &store {
            Some(store) if !id.is_empty() => store.save_session(Some(id), &updated).map(|_| ()),
            _ => Ok(()),
        };
        link.add_status(match saved {
            Ok(()) => format!("Nowy serwer, zapamiętano jego klucz: {fp}"),
            Err(e) => format!("Nowy serwer, klucz {fp} (nie zapisano: {e})"),
        });
    }
    Ok(link)
}

/// Pyta o hasło na ekranie (znaki jako `*`). `None` = Esc albo F12.
fn ask_password(ui: &mut Ui, term: &mut Terminal, prompt: &str) -> Option<String> {
    use std::time::Duration;
    term.reset_view();
    let enc = term.encoding();
    term.set_encoding(term_core::Encoding::Utf8);
    term.feed(format!("\r\n\x1b[0;1;33m{prompt}\x1b[0m").as_bytes());
    let mut console = ui::ConsoleKeys::new();
    let mut pressed = Vec::new();
    let mut password = String::new();
    let result = loop {
        pressed.clear();
        poll_keys(ui, &mut console, &mut pressed);
        let mut done = None;
        for &key in &pressed {
            match key {
                Key::Enter => {
                    done = Some(Some(std::mem::take(&mut password)));
                    break;
                }
                Key::Escape | Key::F(12) => {
                    done = Some(None);
                    break;
                }
                Key::Backspace => {
                    if password.pop().is_some() {
                        term.feed(b"\x08 \x08");
                    }
                }
                Key::Char(c) => {
                    password.push(c);
                    term.feed(b"*");
                }
                _ => {}
            }
        }
        if let Some(r) = done {
            break r;
        }
        ui.display.render(term);
        std::thread::sleep(Duration::from_millis(10));
    };
    term.feed(b"\r\n");
    term.set_encoding(enc);
    ui.display.render(term);
    result
}

fn layout(l: KeyboardLayout) -> ps2::Layout {
    match l {
        KeyboardLayout::PlProgrammer => ps2::Layout::PlProgrammer,
        KeyboardLayout::Us => ps2::Layout::Us,
        KeyboardLayout::De => ps2::Layout::De,
    }
}

fn new_terminal(session: &Session) -> Terminal {
    let t = &session.terminal;
    let mut term = Terminal::new(TIMING.cols(), TIMING.rows(), t.scrollback as usize);
    term.set_encoding(t.encoding);
    term.set_implicit_cr(t.implicit_cr);
    term
}

/// Komunikat terminala (nie z łącza), wyróżniony kolorem.
fn notice(term: &mut Terminal, text: &str) {
    // Komunikaty są zawsze w UTF-8, niezależnie od kodowania sesji.
    let enc = term.encoding();
    term.set_encoding(term_core::Encoding::Utf8);
    term.feed(format!("\r\n\x1b[0;1;36m[ESPTerm] {text}\x1b[0m\r\n").as_bytes());
    term.set_encoding(enc);
}

/// `config.toml` z karty (albo domyślny).
fn load_config(have_sd: bool) -> Config {
    if !have_sd {
        return Config::default();
    }
    let store = Store::new(sd::CONFIG_DIR);
    if let Err(e) = store.init() {
        warn!("nie mogę utworzyć {}: {e}", sd::CONFIG_DIR);
        return Config::default();
    }
    store.load_config().unwrap_or_else(|e| {
        warn!("{e}");
        Config::default()
    })
}

/// Sesje z karty (wczytywane od nowa przy każdym wejściu do menu) i na końcu
/// wbudowana sesja domyślna. Pliki z błędami też są na liście, z opisem błędu.
fn load_sessions(have_sd: bool) -> Vec<(String, Result<Session, String>)> {
    let fallback = Session {
        name: "Wbudowana: UART 115200 8N1".into(),
        terminal: Default::default(),
        transport: TransportCfg::Serial(SerialSettings::default()),
    };
    let mut out = Vec::new();
    if have_sd {
        let store = Store::new(sd::CONFIG_DIR);
        match store.list_sessions() {
            Ok(list) => {
                if list.is_empty() {
                    // Pusta karta: zapisz przykładową sesję do edycji.
                    match store.save_session(None, &fallback) {
                        Ok(id) => info!("zapisano przykładową sesję {id}"),
                        Err(e) => warn!("nie mogę zapisać przykładowej sesji: {e}"),
                    }
                }
                for (id, s) in list {
                    out.push((id, s.map_err(|e| e.to_string())));
                }
            }
            Err(e) => warn!("{e}"),
        }
    }
    out.push((String::new(), Ok(fallback)));
    out
}

/// Główna pętla sesji: łącze → emulator → ekran, klawiatura → łącze.
fn run_session(
    session: &Session,
    term: &mut Terminal,
    link: &mut dyn Transport,
    ui: &mut Ui,
) -> anyhow::Result<()> {
    let t = &session.terminal;
    let encoder = KeyEncoder {
        encoding: t.encoding,
        backspace: t.backspace,
        enter: t.enter,
    };
    info!("połączono: {}", link.describe());
    notice(term, &format!("{} — {}", session.name, link.describe()));

    let mut rx = [0u8; 1024];
    let mut tx = Vec::with_capacity(64);
    let mut keys = Vec::with_capacity(16);
    loop {
        let n = link.read(&mut rx, 2)?;
        if n > 0 {
            term.feed(&rx[..n]);
            let resp = term.take_response();
            if !resp.is_empty() {
                link.write_all(&resp)?;
            }
        }

        tx.clear();
        ui.console.poll(&mut tx);
        keys.clear();
        if let Some(kb) = ui.keyboard.as_mut() {
            kb.poll(&mut keys);
        }
        for k in &keys {
            if k.key == Key::F(12) {
                info!("powrót do menu");
                return Ok(());
            }
            if !local_key(term, k.key, k.mods) {
                encoder.encode(k.key, k.mods, term.modes(), &mut tx);
            }
        }
        if !tx.is_empty() {
            term.reset_view();
            if t.local_echo {
                term.feed(&tx);
            }
            link.write_all(&tx)?;
        }

        if let Some(status) = link.take_status() {
            notice(term, &status);
        }
        ui.display.render(term);
        if term.take_bell() {
            // TODO: krótki dźwięk na GPIO25 (board::AUDIO_OUT).
        }
    }
}

/// Skróty obsługiwane lokalnie, niewysyłane na łącze. Zwraca `true`, gdy obsłużony.
fn local_key(term: &mut Terminal, key: Key, mods: Mods) -> bool {
    let page = (term.rows() / 2) as isize;
    match (key, mods) {
        (
            Key::PageUp,
            Mods {
                shift: true,
                ctrl: false,
                alt: false,
            },
        ) => term.scroll_view(page),
        (
            Key::PageDown,
            Mods {
                shift: true,
                ctrl: false,
                alt: false,
            },
        ) => term.scroll_view(-page),
        _ => return false,
    }
    true
}
