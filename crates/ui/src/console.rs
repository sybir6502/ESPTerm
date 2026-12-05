//! Klawisze z konsoli USB (`espflash monitor`): bajty → [`Key`].
//!
//! Obsługuje to, czego potrzebują ekrany terminala: znaki, Enter,
//! Backspace, strzałki (`ESC [ A` itd.), Delete, PgUp/PgDn i F1–F12.

use term_core::Key;

#[derive(Default)]
pub struct ConsoleKeys {
    state: State,
    /// Liczba w sekwencji `ESC [ n ~`.
    param: u16,
    /// `ESC O`: F1–F4 (`ESC O P`…`S`).
    ss3: bool,
}

#[derive(Default, Clone, Copy, PartialEq, Eq)]
enum State {
    #[default]
    Ground,
    Escape,
    Csi,
}

impl ConsoleKeys {
    pub fn new() -> Self {
        Self::default()
    }

    /// Przetwarza jeden bajt; zwraca klawisz, gdy sekwencja jest pełna.
    pub fn push(&mut self, b: u8) -> Option<Key> {
        match (self.state, b) {
            (State::Ground, 0x1B) => {
                self.state = State::Escape;
                None
            }
            (State::Ground, b'\r' | b'\n') => Some(Key::Enter),
            (State::Ground, 0x7F | 0x08) => Some(Key::Backspace),
            (State::Ground, b'\t') => Some(Key::Tab),
            (State::Ground, 0x20..=0x7E) => Some(Key::Char(b as char)),
            (State::Ground, _) => None,
            (State::Escape, b'[' | b'O') => {
                self.state = State::Csi;
                self.param = 0;
                self.ss3 = b == b'O';
                None
            }
            (State::Escape, _) => {
                self.state = State::Ground;
                Some(Key::Escape)
            }
            (State::Csi, d @ b'0'..=b'9') => {
                self.param = self
                    .param
                    .saturating_mul(10)
                    .saturating_add((d - b'0') as u16);
                None
            }
            (State::Csi, b';') => None,
            (State::Csi, b) => {
                self.state = State::Ground;
                match b {
                    b'A' => Some(Key::Up),
                    b'B' => Some(Key::Down),
                    b'C' => Some(Key::Right),
                    b'D' => Some(Key::Left),
                    b'H' => Some(Key::Home),
                    b'F' => Some(Key::End),
                    b'P'..=b'S' if self.ss3 => Some(Key::F(b - b'P' + 1)),
                    b'~' => match self.param {
                        1 | 7 => Some(Key::Home),
                        2 => Some(Key::Insert),
                        3 => Some(Key::Delete),
                        4 | 8 => Some(Key::End),
                        5 => Some(Key::PageUp),
                        6 => Some(Key::PageDown),
                        11..=15 => Some(Key::F((self.param - 10) as u8)),
                        17..=21 => Some(Key::F((self.param - 11) as u8)),
                        23 | 24 => Some(Key::F((self.param - 12) as u8)),
                        _ => None,
                    },
                    _ => None,
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn keys(bytes: &[u8]) -> Vec<Key> {
        let mut c = ConsoleKeys::new();
        bytes.iter().filter_map(|&b| c.push(b)).collect()
    }

    #[test]
    fn decodes_keys() {
        assert_eq!(
            keys(b"1\r\x1b[A\x1b[B\x1bOAx"),
            [
                Key::Char('1'),
                Key::Enter,
                Key::Up,
                Key::Down,
                Key::Up,
                Key::Char('x')
            ]
        );
        assert_eq!(
            keys(b"\x1bOQ\x1b[3~\x1b[24~\x1b[15~\x1b[5~"),
            [Key::F(2), Key::Delete, Key::F(12), Key::F(5), Key::PageUp]
        );
    }
}
