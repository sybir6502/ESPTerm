//! Zamiana naciśnięć klawiszy na bajty wysyłane na łącze.

use crate::encoding::Encoding;
use crate::terminal::Modes;
use alloc::vec::Vec;

/// Klawisz niezależny od sprzętu. Sterownik PS/2 tłumaczy scancode'y na ten typ.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Key {
    Char(char),
    Enter,
    Backspace,
    Tab,
    Escape,
    Up,
    Down,
    Left,
    Right,
    Home,
    End,
    PageUp,
    PageDown,
    Insert,
    Delete,
    /// Klawisze funkcyjne F1–F12.
    F(u8),
}

/// Modyfikatory.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Mods {
    pub shift: bool,
    pub ctrl: bool,
    pub alt: bool,
}

impl Mods {
    pub const NONE: Mods = Mods {
        shift: false,
        ctrl: false,
        alt: false,
    };

    /// Parametr modyfikatora xterm: 1 + shift + 2·alt + 4·ctrl.
    fn xterm_param(self) -> u8 {
        1 + self.shift as u8 + 2 * self.alt as u8 + 4 * self.ctrl as u8
    }
    fn any(self) -> bool {
        self.shift || self.ctrl || self.alt
    }
}

/// Co wysyła Backspace.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "serde", serde(rename_all = "kebab-case"))]
pub enum BackspaceKey {
    /// DEL (0x7F): standard w Linuksie i xterm.
    #[default]
    Del,
    /// BS (0x08, ^H): starsze systemy i część urządzeń.
    Bs,
}

/// Co wysyła Enter.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "serde", serde(rename_all = "kebab-case"))]
pub enum EnterKey {
    #[default]
    Cr,
    CrLf,
    Lf,
}

/// Ustawienia kodowania klawiatury dla danej sesji.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct KeyEncoder {
    pub encoding: Encoding,
    pub backspace: BackspaceKey,
    pub enter: EnterKey,
}

impl KeyEncoder {
    /// Dopisuje do `out` bajty dla klawisza z modyfikatorami.
    /// `modes` to bieżące tryby terminala (DECCKM, LNM).
    pub fn encode(&self, key: Key, mods: Mods, modes: &Modes, out: &mut Vec<u8>) {
        match key {
            Key::Char(c) => self.encode_char(c, mods, out),
            Key::Enter => {
                if mods.alt {
                    out.push(0x1b);
                }
                match (self.enter, modes.newline) {
                    (EnterKey::CrLf, _) | (EnterKey::Cr, true) => out.extend_from_slice(b"\r\n"),
                    (EnterKey::Cr, false) => out.push(b'\r'),
                    (EnterKey::Lf, _) => out.push(b'\n'),
                }
            }
            Key::Backspace => {
                if mods.alt {
                    out.push(0x1b);
                }
                let (normal, ctrl) = match self.backspace {
                    BackspaceKey::Del => (0x7f, 0x08),
                    BackspaceKey::Bs => (0x08, 0x7f),
                };
                out.push(if mods.ctrl { ctrl } else { normal });
            }
            Key::Tab if mods.shift => out.extend_from_slice(b"\x1b[Z"),
            Key::Tab => out.push(b'\t'),
            Key::Escape => out.push(0x1b),
            Key::Up => cursor_key(b'A', mods, modes, out),
            Key::Down => cursor_key(b'B', mods, modes, out),
            Key::Right => cursor_key(b'C', mods, modes, out),
            Key::Left => cursor_key(b'D', mods, modes, out),
            Key::Home => cursor_key(b'H', mods, modes, out),
            Key::End => cursor_key(b'F', mods, modes, out),
            Key::Insert => tilde_key(2, mods, out),
            Key::Delete => tilde_key(3, mods, out),
            Key::PageUp => tilde_key(5, mods, out),
            Key::PageDown => tilde_key(6, mods, out),
            Key::F(n @ 1..=4) => {
                let c = b'P' + (n - 1);
                if mods.any() {
                    csi_mod(b"1", mods, c, out);
                } else {
                    out.extend_from_slice(&[0x1b, b'O', c]);
                }
            }
            Key::F(n @ 5..=12) => {
                const CODES: [u8; 8] = [15, 17, 18, 19, 20, 21, 23, 24];
                tilde_key(CODES[(n - 5) as usize], mods, out)
            }
            Key::F(_) => {}
        }
    }

    fn encode_char(&self, c: char, mods: Mods, out: &mut Vec<u8>) {
        if mods.alt {
            out.push(0x1b);
        }
        if mods.ctrl {
            if let Some(b) = ctrl_byte(c) {
                out.push(b);
                return;
            }
        }
        self.encoding.encode_char(c, out);
    }
}

/// Ctrl+znak w stylu ASCII: Ctrl+A = 0x01 … Ctrl+_ = 0x1F, Ctrl+? = DEL.
fn ctrl_byte(c: char) -> Option<u8> {
    match c {
        'a'..='z' => Some(c as u8 - b'a' + 1),
        '@' | ' ' | '2' => Some(0),
        '[' | '3' => Some(0x1b),
        '\\' | '4' => Some(0x1c),
        ']' | '5' => Some(0x1d),
        '^' | '6' => Some(0x1e),
        '_' | '-' | '7' => Some(0x1f),
        '?' | '8' => Some(0x7f),
        'A'..='Z' => Some(c as u8 - b'A' + 1),
        _ => None,
    }
}

fn csi_mod(first: &[u8], mods: Mods, fin: u8, out: &mut Vec<u8>) {
    out.extend_from_slice(b"\x1b[");
    out.extend_from_slice(first);
    out.push(b';');
    push_num(mods.xterm_param(), out);
    out.push(fin);
}

fn cursor_key(c: u8, mods: Mods, modes: &Modes, out: &mut Vec<u8>) {
    if mods.any() {
        csi_mod(b"1", mods, c, out);
    } else if modes.app_cursor {
        out.extend_from_slice(&[0x1b, b'O', c]);
    } else {
        out.extend_from_slice(&[0x1b, b'[', c]);
    }
}

fn tilde_key(code: u8, mods: Mods, out: &mut Vec<u8>) {
    out.extend_from_slice(b"\x1b[");
    push_num(code, out);
    if mods.any() {
        out.push(b';');
        push_num(mods.xterm_param(), out);
    }
    out.push(b'~');
}

fn push_num(n: u8, out: &mut Vec<u8>) {
    if n >= 100 {
        out.push(b'0' + n / 100);
    }
    if n >= 10 {
        out.push(b'0' + (n / 10) % 10);
    }
    out.push(b'0' + n % 10);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::encoding::Codepage;

    fn enc(k: &KeyEncoder, key: Key, mods: Mods, modes: &Modes) -> Vec<u8> {
        let mut v = Vec::new();
        k.encode(key, mods, modes, &mut v);
        v
    }

    #[test]
    fn basic_keys() {
        let k = KeyEncoder::default();
        let m = Modes::default();
        assert_eq!(enc(&k, Key::Char('ą'), Mods::NONE, &m), "ą".as_bytes());
        assert_eq!(enc(&k, Key::Enter, Mods::NONE, &m), b"\r");
        assert_eq!(enc(&k, Key::Backspace, Mods::NONE, &m), b"\x7f");
        assert_eq!(enc(&k, Key::Up, Mods::NONE, &m), b"\x1b[A");
        assert_eq!(enc(&k, Key::F(1), Mods::NONE, &m), b"\x1bOP");
        assert_eq!(enc(&k, Key::F(12), Mods::NONE, &m), b"\x1b[24~");
        assert_eq!(enc(&k, Key::Delete, Mods::NONE, &m), b"\x1b[3~");
    }

    #[test]
    fn modifiers() {
        let k = KeyEncoder::default();
        let m = Modes::default();
        let ctrl = Mods {
            ctrl: true,
            ..Mods::NONE
        };
        let alt = Mods {
            alt: true,
            ..Mods::NONE
        };
        assert_eq!(enc(&k, Key::Char('c'), ctrl, &m), b"\x03");
        assert_eq!(enc(&k, Key::Char('x'), alt, &m), b"\x1bx");
        assert_eq!(enc(&k, Key::Right, ctrl, &m), b"\x1b[1;5C");
        assert_eq!(
            enc(
                &k,
                Key::PageUp,
                Mods {
                    shift: true,
                    ..Mods::NONE
                },
                &m
            ),
            b"\x1b[5;2~"
        );
    }

    #[test]
    fn app_cursor_mode() {
        let k = KeyEncoder::default();
        let m = Modes {
            app_cursor: true,
            ..Modes::default()
        };
        assert_eq!(enc(&k, Key::Left, Mods::NONE, &m), b"\x1bOD");
    }

    #[test]
    fn legacy_and_settings() {
        let k = KeyEncoder {
            encoding: Encoding::Legacy(Codepage::Iso8859_2),
            backspace: BackspaceKey::Bs,
            enter: EnterKey::CrLf,
        };
        let m = Modes::default();
        assert_eq!(enc(&k, Key::Char('ł'), Mods::NONE, &m), [0xB3]);
        assert_eq!(enc(&k, Key::Char('€'), Mods::NONE, &m), b"?");
        assert_eq!(enc(&k, Key::Backspace, Mods::NONE, &m), [0x08]);
        assert_eq!(enc(&k, Key::Enter, Mods::NONE, &m), b"\r\n");
    }
}
