//! Podgląd menu wyboru sesji (przykładowe sesje z `examples/sdcard`).
//!
//! cargo run -p vga --example menu_preview -- menu.ppm

use term_core::Terminal;
use vga::{render::preview_rgb, timing::VGA_640X480_60, Screen};

fn main() {
    let path = std::env::args().nth(1).unwrap_or_else(|| "menu.ppm".into());
    let t = VGA_640X480_60;
    let root = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../examples/sdcard/vga32term"
    );
    let store = session::Store::new(root);
    let entries = store
        .list_sessions()
        .expect("lista sesji")
        .into_iter()
        .map(|(id, s)| match s {
            Ok(s) => {
                let problem = matches!(
                    s.transport,
                    session::Transport::Telnet(_) | session::Transport::Ssh(_)
                )
                .then(|| format!("łącze {} jeszcze nieobsługiwane", s.transport.kind_name()));
                ui::Entry::new(&s, problem)
            }
            Err(e) => ui::Entry::broken(&id, e.to_string()),
        })
        .collect();
    let mut menu = ui::Menu::new("ESPTerm 0.1.0", entries);
    menu.start_countdown(3, 5);
    menu.key(term_core::Key::Down);
    menu.start_countdown(2, 5);

    let screen = Screen::new_leaked(t.cols(), t.rows());
    let mut term = Terminal::new(t.cols(), t.rows(), 0);
    menu.draw(&mut term);
    screen.update(&mut term);
    let img = preview_rgb(&screen);
    let (w, h) = (t.cols() * 8, t.rows() * 16);
    let mut out = format!("P6\n{w} {h}\n255\n").into_bytes();
    out.extend_from_slice(&img);
    std::fs::write(&path, out).expect("zapis obrazu");
    eprintln!("zapisano {path} ({w}×{h})");
}
