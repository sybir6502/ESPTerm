//! Podgląd ekranu na PC: renderuje ekran demonstracyjny tą samą funkcją,
//! której używa przerwanie VGA, i zapisuje go jako obraz PPM.
//!
//! cargo run -p vga --example preview -- podglad.ppm

use term_core::Terminal;
use vga::{render::preview_rgb, timing::VGA_640X480_60, Screen};

fn main() {
    let path = std::env::args()
        .nth(1)
        .unwrap_or_else(|| "preview.ppm".into());
    let t = VGA_640X480_60;
    let screen = Screen::new_leaked(t.cols(), t.rows());
    let mut term = Terminal::new(t.cols(), t.rows(), 0);

    let mut demo = String::new();
    demo.push_str("\x1b[44;97m\x1b[2J\x1b[H");
    demo.push_str("\x1b[1;1H\x1b[30;46m Plik  Edycja  Widok  Pomoc                                         ESPTerm 0.1 \x1b[44;97m");
    demo.push_str("\x1b[3;3H┌──────────────── Sesje ─────────────────┐");
    for (i, s) in [
        "Router Cisco (konsola)   9600 8N1",
        "Stary Unix (ISO-8859-2)  19200 7E1",
        "Serwer domowy (SSH)      192.168.1.10",
        "Moduł HC-05 (Bluetooth)  98:D3:31:F5",
    ]
    .iter()
    .enumerate()
    {
        let sel = if i == 2 { "\x1b[30;46m" } else { "" };
        demo.push_str(&format!("\x1b[{};3H│ {sel}{s:<38}\x1b[44;97m │", 4 + i));
    }
    demo.push_str("\x1b[8;3H└────────────────────────────────────────┘");
    demo.push_str("\x1b[10;3H\x1b[93mZażółć gęślą jaźń\x1b[97m  ZAŻÓŁĆ GĘŚLĄ JAŹŃ  € „cytat” — …");
    demo.push_str("\x1b[11;3HПривет, мир!  αβγδε  ♠♥♦♣  ←↑→↓  ░▒▓█ ▀▄▌▐");
    demo.push_str("\x1b[13;3H");
    for c in 0..16 {
        demo.push_str(&format!("\x1b[48;5;{c}m  "));
    }
    demo.push_str("\x1b[44m\x1b[14;3H");
    for c in (16..232).step_by(6) {
        demo.push_str(&format!("\x1b[48;5;{c}m "));
    }
    demo.push_str("\x1b[44m\x1b[16;3H\x1b[1mpogrubiony\x1b[0;44;97m \x1b[4mpodkreślony\x1b[24m \x1b[9mprzekreślony\x1b[29m \x1b[7m odwrócony \x1b[27m");
    demo.push_str("\x1b[18;3H\x1b[40;37m user@serwer:~$ ls -l --color                                           ");
    demo.push_str("\x1b[19;3H\x1b[40;37m drwxr-xr-x 2 user user 4096 gru  5 08:21 \x1b[1;34mdokumenty\x1b[0;40;37m                       ");
    demo.push_str("\x1b[20;3H\x1b[40;37m -rwxr-xr-x 1 user user  812 gru  5 08:22 \x1b[1;32mskrypt.sh\x1b[0;40;37m                       ");
    demo.push_str("\x1b[21;3H\x1b[40;37m user@serwer:~$ ");
    demo.push_str("\x1b[30;1H\x1b[30;46m F1 Pomoc  F2 Połącz  F4 Edytuj  F8 Usuń  F10 Wyjście          UART 115200 8N1 ");
    demo.push_str("\x1b[21;19H\x1b[2 q");
    term.feed(demo.as_bytes());
    screen.update(&mut term);

    let img = preview_rgb(&screen);
    let (w, h) = (t.cols() * 8, t.rows() * 16);
    let mut out = format!("P6\n{w} {h}\n255\n").into_bytes();
    out.extend_from_slice(&img);
    std::fs::write(&path, out).expect("zapis obrazu");
    eprintln!("zapisano {path} ({w}×{h})");
}
