//! Smart terminal na TTGO VGA32 v1.4.
//!
//! Stan: szkielet. Działa ścieżka karta SD → wybór sesji → łącze UART →
//! emulator terminala. Obraz i klawiatura są tymczasowo na konsoli USB,
//! dopóki nie powstaną sterowniki VGA i PS/2 (zob. README).

mod board;
mod display;
mod input;
mod sd;
mod transport;

use display::{Display, LogDisplay};
use esp_idf_svc::hal::prelude::Peripherals;
use log::{error, info, warn};
use session::{SerialSettings, Session, Store, Transport as TransportCfg};
use term_core::{KeyEncoder, Terminal};
use transport::{serial::SerialTransport, Transport};

const COLS: usize = 80;
const ROWS: usize = 30;

fn main() -> anyhow::Result<()> {
    esp_idf_svc::sys::link_patches();
    esp_idf_svc::log::EspLogger::initialize_default();
    info!("VGA32 Term {}", env!("CARGO_PKG_VERSION"));

    let p = Peripherals::take()?;
    let pins = p.pins;

    // Piny muszą się zgadzać z board.rs (SD_CLK, SD_MOSI, SD_MISO, SD_CS).
    let sd_card = match sd::mount(p.spi3, pins.gpio14, pins.gpio12, pins.gpio2, pins.gpio13) {
        Ok(m) => Some(m),
        Err(e) => {
            warn!("brak karty SD ({e:#}); używam sesji domyślnej");
            None
        }
    };
    let session = choose_session(sd_card.is_some());
    info!("sesja: {}", session.name);

    // UART2 na pinach SERIAL_TX/SERIAL_RX z board.rs.
    let mut uart = p.uart2;
    let (mut tx, mut rx) = (pins.gpio26, pins.gpio34);

    loop {
        let result = match &session.transport {
            TransportCfg::Serial(s) => SerialTransport::open(&mut uart, &mut tx, &mut rx, s)
                .and_then(|mut link| run_session(&session, &mut link)),
            other => Err(anyhow::anyhow!(
                "łącze {} jeszcze nie zaimplementowane",
                other.kind_name()
            )),
        };
        if let Err(e) = result {
            error!("sesja zakończona błędem: {e:#}");
        }
        // Na razie po prostu ponawiamy; docelowo powrót do menu sesji.
        std::thread::sleep(std::time::Duration::from_secs(3));
    }
}

/// Sesja z `autostart` z config.toml, pierwsza poprawna z karty albo domyślna.
fn choose_session(have_sd: bool) -> Session {
    let fallback = Session {
        name: "Domyślna (UART 115200 8N1)".into(),
        terminal: Default::default(),
        transport: TransportCfg::Serial(SerialSettings::default()),
    };
    if !have_sd {
        return fallback;
    }
    let store = Store::new(sd::CONFIG_DIR);
    if let Err(e) = store.init() {
        warn!("nie mogę utworzyć {}: {e}", sd::CONFIG_DIR);
        return fallback;
    }
    let config = store.load_config().unwrap_or_else(|e| {
        warn!("{e}");
        Default::default()
    });
    if let Some(id) = &config.autostart {
        match store.load_session(id) {
            Ok(s) => return s,
            Err(e) => warn!("autostart {id}: {e}"),
        }
    }
    match store.list_sessions() {
        Ok(list) => {
            for (id, s) in list {
                match s {
                    Ok(s) => return s,
                    Err(e) => warn!("sesja {id}: {e}"),
                }
            }
            // Pusta karta: zapisz przykładową sesję do edycji.
            if let Err(e) = store.save_session(None, &fallback) {
                warn!("nie mogę zapisać przykładowej sesji: {e}");
            }
        }
        Err(e) => warn!("{e}"),
    }
    fallback
}

/// Główna pętla sesji: łącze → emulator → ekran, klawiatura → łącze.
fn run_session(session: &Session, link: &mut dyn Transport) -> anyhow::Result<()> {
    let t = &session.terminal;
    let mut term = Terminal::new(COLS, ROWS, t.scrollback as usize);
    term.set_encoding(t.encoding);
    term.set_implicit_cr(t.implicit_cr);
    // Docelowo zamienia klawisze PS/2 na bajty; teraz konsola wysyła gotowe bajty.
    let _keys = KeyEncoder {
        encoding: t.encoding,
        backspace: t.backspace,
        enter: t.enter,
    };
    let mut display = LogDisplay::new();
    let mut input = input::ConsoleInput::new();
    info!("połączono: {}", link.describe());

    let mut rx = [0u8; 1024];
    let mut tx = Vec::with_capacity(64);
    loop {
        let n = link.read(&mut rx, 5)?;
        if n > 0 {
            term.feed(&rx[..n]);
            let resp = term.take_response();
            if !resp.is_empty() {
                link.write_all(&resp)?;
            }
        }

        tx.clear();
        input.poll(&mut tx);
        if !tx.is_empty() {
            term.reset_view();
            if t.local_echo {
                term.feed(&tx);
            }
            link.write_all(&tx)?;
        }

        display.render(&mut term);
        if term.take_bell() {
            // TODO: krótki dźwięk na GPIO25 (board::AUDIO_OUT).
        }
    }
}
