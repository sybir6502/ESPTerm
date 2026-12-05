//! Smart terminal na TTGO VGA32 v1.4.
//!
//! Stan: karta SD → wybór sesji → łącze UART → emulator terminala →
//! monitor VGA; klawiatura PS/2. Konsola USB działa równolegle jako
//! dodatkowe wejście (i jako ekran zastępczy, gdy VGA się nie uruchomi).

mod board;
mod display;
mod input;
mod sd;
mod transport;

use display::{Display, LogDisplay, VgaDisplay};
use esp_idf_svc::hal::peripherals::Peripherals;
use input::{ConsoleInput, Ps2Input};
use log::{error, info, warn};
use session::{Config, KeyboardLayout, SerialSettings, Session, Store, Transport as TransportCfg};
use term_core::{Key, KeyEncoder, Mods, Terminal};
use transport::bluetooth::{BluetoothTransport, BtStack};
use transport::{serial::SerialTransport, Transport};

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
    let (config, session) = load_settings(sd_card.is_some());
    info!("sesja: {}", session.name);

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

    // Bluetooth startuje dopiero przy pierwszej sesji Bluetooth: stos zajmuje
    // sporo RAM, a sesja szeregowa go nie potrzebuje.
    let mut modem = Some(p.modem);
    let mut bt: Option<BtStack> = None;

    // UART2 na pinach SERIAL_TX/SERIAL_RX z board.rs (gniazdo PS/2 myszy).
    let mut uart = p.uart2;
    let (mut tx, mut rx) = (pins.gpio26, pins.gpio27);

    loop {
        let mut term = new_terminal(&session);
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
            .and_then(|mut link| run_session(&session, &mut term, &mut link, &mut ui)),
            TransportCfg::Bluetooth(s) => start_bluetooth(&mut bt, &mut modem)
                .and_then(|stack| BluetoothTransport::open(stack, s))
                .and_then(|mut link| run_session(&session, &mut term, &mut link, &mut ui)),
            other => Err(anyhow::anyhow!(
                "łącze {} jeszcze nie zaimplementowane",
                other.kind_name()
            )),
        };
        if let Err(e) = result {
            error!("sesja zakończona błędem: {e:#}");
            notice(&mut term, &format!("Błąd: {e:#}. Ponowna próba za 3 s."));
            ui.display.render(&mut term);
        }
        // Na razie po prostu ponawiamy; docelowo powrót do menu sesji.
        std::thread::sleep(std::time::Duration::from_secs(3));
    }
}

/// Uruchamia stos Bluetooth przy pierwszym użyciu.
fn start_bluetooth<'a>(
    bt: &'a mut Option<BtStack>,
    modem: &mut Option<esp_idf_svc::hal::modem::Modem<'static>>,
) -> anyhow::Result<&'a BtStack> {
    if bt.is_none() {
        let modem = modem
            .take()
            .ok_or_else(|| anyhow::anyhow!("Bluetooth nie uruchomił się wcześniej"))?;
        // NVS przechowuje klucze sparowanych urządzeń.
        let nvs = esp_idf_svc::nvs::EspDefaultNvsPartition::take()
            .map_err(|e| warn!("brak NVS ({e}); parowanie nie zostanie zapamiętane"))
            .ok();
        *bt = Some(BtStack::start(modem, nvs)?);
    }
    Ok(bt.as_ref().unwrap())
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

/// Ustawienia z karty: `config.toml` i sesja z `autostart`, pierwsza
/// poprawna albo domyślna.
fn load_settings(have_sd: bool) -> (Config, Session) {
    let fallback = Session {
        name: "Domyślna (UART 115200 8N1)".into(),
        terminal: Default::default(),
        transport: TransportCfg::Serial(SerialSettings::default()),
    };
    if !have_sd {
        return (Config::default(), fallback);
    }
    let store = Store::new(sd::CONFIG_DIR);
    if let Err(e) = store.init() {
        warn!("nie mogę utworzyć {}: {e}", sd::CONFIG_DIR);
        return (Config::default(), fallback);
    }
    let config = store.load_config().unwrap_or_else(|e| {
        warn!("{e}");
        Config::default()
    });
    if let Some(id) = &config.autostart {
        match store.load_session(id) {
            Ok(s) => return (config, s),
            Err(e) => warn!("autostart {id}: {e}"),
        }
    }
    match store.list_sessions() {
        Ok(list) => {
            let empty = list.is_empty();
            for (id, s) in list {
                match s {
                    // Bez `autostart` wybieramy pierwszą sesję, którą umiemy otworzyć.
                    Ok(s)
                        if matches!(
                            s.transport,
                            TransportCfg::Serial(_) | TransportCfg::Bluetooth(_)
                        ) =>
                    {
                        return (config, s)
                    }
                    Ok(s) => info!(
                        "sesja {id}: łącze {} jeszcze nieobsługiwane, pomijam",
                        s.transport.kind_name()
                    ),
                    Err(e) => warn!("sesja {id}: {e}"),
                }
            }
            // Pusta karta: zapisz przykładową sesję do edycji.
            if empty {
                if let Err(e) = store.save_session(None, &fallback) {
                    warn!("nie mogę zapisać przykładowej sesji: {e}");
                }
            }
        }
        Err(e) => warn!("{e}"),
    }
    (config, fallback)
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
