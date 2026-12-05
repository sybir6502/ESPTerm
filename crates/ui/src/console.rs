//! Klawisze z konsoli USB (`espflash monitor`): bajty → [`Key`].
//!
//! Obsługuje tylko to, czego potrzebują ekrany terminala: znaki, Enter,
//! Backspace i strzałki (`ESC [ A` itd.).

use term_core::Key;

#[derive(Default)]
pub struct ConsoleKeys {
    state: State,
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
                None
            }
            (State::Escape, _) => {
                self.state = State::Ground;
                Some(Key::Escape)
            }
            (State::Csi, b'0'..=b'9' | b';') => None,
            (State::Csi, b) => {
                self.state = State::Ground;
                match b {
                    b'A' => Some(Key::Up),
                    b'B' => Some(Key::Down),
                    b'C' => Some(Key::Right),
                    b'D' => Some(Key::Left),
                    b'H' => Some(Key::Home),
                    b'F' => Some(Key::End),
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
    }
}
