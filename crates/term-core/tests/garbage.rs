//! Śmieci na łączu (zła prędkość, zakłócenia) nie mogą wywołać paniki.

use term_core::{Codepage, Encoding, Terminal};

struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        // xorshift64*
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }
}

/// Losowe bajty z dużą liczbą sekwencji sterujących.
fn noisy(rng: &mut Rng, len: usize) -> Vec<u8> {
    const PIECES: &[&[u8]] = &[
        b"\x1b[",
        b"\x1b[?",
        b";",
        b"1049h",
        b"1049l",
        b"\x1b(0",
        b"\x1b7",
        b"\x1b8",
        b"\x1bM",
        b"\x1b]0;",
        b"\x07",
        b"\r\n",
        b"\t",
        b"\x1b[r",
        b"\x1b[2;5r",
        b"\x1b[?6h",
        b"m",
        b"H",
        b"L",
        b"M",
        b"P",
        b"@",
        b"X",
        b"J",
        b"K",
        b"b",
        b"S",
        b"T",
        b"99",
        b"65535",
        "zażółć".as_bytes(),
    ];
    let mut v = Vec::with_capacity(len);
    while v.len() < len {
        let r = rng.next();
        if r % 3 == 0 {
            v.extend_from_slice(PIECES[(r >> 8) as usize % PIECES.len()]);
        } else {
            v.push((r >> 16) as u8);
        }
    }
    v
}

#[test]
fn random_input_never_panics() {
    let mut rng = Rng(0x1234_5678_9abc_def1);
    for round in 0..300 {
        let (cols, rows) = (
            1 + (rng.next() % 100) as usize,
            1 + (rng.next() % 40) as usize,
        );
        let mut t = Terminal::new(cols, rows, 50);
        if round % 3 == 1 {
            t.set_encoding(Encoding::Legacy(Codepage::Cp437));
        }
        for _ in 0..20 {
            let len = (rng.next() % 512) as usize;
            let data = noisy(&mut rng, len);
            t.feed(&data);
            let _ = t.take_response();
            if rng.next() % 10 == 0 {
                t.resize(
                    1 + (rng.next() % 100) as usize,
                    1 + (rng.next() % 40) as usize,
                );
            }
            if rng.next() % 7 == 0 {
                t.scroll_view((rng.next() % 30) as isize - 15);
            }
            if let Some((r, c)) = t.cursor() {
                assert!(r < t.rows() && c < t.cols());
            }
            for row in 0..t.rows() {
                let _ = t.view_line(row);
                t.take_dirty(row);
            }
        }
    }
}
