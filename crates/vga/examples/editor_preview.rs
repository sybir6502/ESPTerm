//! Podgląd edytora sesji (sesja UART w trakcie edycji prędkości).
//!
//! cargo run -p vga --example editor_preview -- edytor.ppm

use term_core::{Key, Terminal};
use vga::{render::preview_rgb, timing::VGA_640X480_60, Screen};

fn main() {
    let path = std::env::args().nth(1).unwrap_or_else(|| "edytor.ppm".into());
    let t = VGA_640X480_60;
    let mut session = ui::SessionForm::blank();
    session.name = "Router Cisco (konsola)".into();
    let mut editor = ui::Editor::new(ui::SessionForm::new(session, false));
    for k in [Key::Down, Key::Down, Key::Left, Key::Left, Key::Left] {
        editor.key(k);
    }

    let screen = Screen::new_leaked(t.cols(), t.rows());
    let mut term = Terminal::new(t.cols(), t.rows(), 0);
    editor.draw(&mut term);
    screen.update(&mut term);
    let img = preview_rgb(&screen);
    let (w, h) = (t.cols() * 8, t.rows() * 16);
    let mut out = format!("P6\n{w} {h}\n255\n").into_bytes();
    out.extend_from_slice(&img);
    std::fs::write(&path, out).expect("zapis obrazu");
    eprintln!("zapisano {path} ({w}×{h})");
}
