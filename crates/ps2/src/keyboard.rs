//! Kody klawiszy zestawu 2 → klawisze terminala, z układem klawiatury.

use pc_keyboard::layouts::{De105Key, Us104Key};
use pc_keyboard::{
    DecodedKey, HandleControl, KeyCode, KeyState, KeyboardLayout, Modifiers, ScancodeSet,
    ScancodeSet2,
};
use term_core::{Key, Mods};

/// Układ klawiatury.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Layout {
    /// Polski (programisty): US z polskimi znakami pod prawym Alt.
    #[default]
    PlProgrammer,
    Us,
    De,
}

/// Naciśnięty klawisz z modyfikatorami.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct KeyInput {
    pub key: Key,
    pub mods: Mods,
}

/// Stan klawiatury: modyfikatory, Caps Lock, Num Lock.
pub struct Keyboard {
    set2: ScancodeSet2,
    layout: Layout,
    m: Modifiers,
}

impl Keyboard {
    pub fn new(layout: Layout) -> Self {
        let m = Modifiers {
            numlock: true,
            ..Modifiers::default()
        };
        Keyboard {
            set2: ScancodeSet2::new(),
            layout,
            m,
        }
    }

    pub fn set_layout(&mut self, layout: Layout) {
        self.layout = layout;
    }

    /// Stan lampek do ewentualnego wysłania do klawiatury: (Num, Caps).
    pub fn locks(&self) -> (bool, bool) {
        (self.m.numlock, self.m.capslock)
    }

    /// Przetwarza bajt od klawiatury. Zwraca klawisz, gdy został naciśnięty
    /// (także autopowtarzanie).
    pub fn process_byte(&mut self, b: u8) -> Option<KeyInput> {
        // Odpowiedzi na polecenia (ACK, wynik autotestu, echo, „powtórz”)
        // nie są kodami klawiszy w zestawie 2.
        if matches!(b, 0xFA | 0xAA | 0xFC | 0xFD | 0xEE | 0xFE | 0x00 | 0xFF) {
            return None;
        }
        let ev = match self.set2.advance_state(b) {
            Ok(Some(ev)) => ev,
            _ => return None,
        };
        let down = ev.state == KeyState::Down;
        let m = &mut self.m;
        match ev.code {
            KeyCode::LShift => m.lshift = down,
            KeyCode::RShift => m.rshift = down,
            KeyCode::LControl => m.lctrl = down,
            KeyCode::RControl => m.rctrl = down,
            KeyCode::LAlt => m.lalt = down,
            KeyCode::RAltGr => m.ralt = down,
            KeyCode::CapsLock if down => m.capslock = !m.capslock,
            KeyCode::NumpadLock if down => m.numlock = !m.numlock,
            _ if down => return self.translate(ev.code),
            _ => {}
        }
        None
    }

    fn translate(&self, code: KeyCode) -> Option<KeyInput> {
        let m = &self.m;
        let altgr_is_alt = self.layout == Layout::Us;
        let mods = Mods {
            shift: m.is_shifted(),
            ctrl: m.is_ctrl(),
            alt: m.lalt || (altgr_is_alt && m.ralt),
        };
        if let Some(key) = special_key(code, m.numlock) {
            return Some(KeyInput { key, mods });
        }
        if self.layout == Layout::PlProgrammer && m.ralt {
            if let Some(c) = polish_altgr(code, m.is_caps()) {
                return Some(KeyInput {
                    key: Key::Char(c),
                    mods: Mods { alt: false, ..mods },
                });
            }
        }
        let decoded = match self.layout {
            Layout::De => De105Key.map_keycode(code, m, HandleControl::Ignore),
            // US bez AltGr: prawy Alt działa jak lewy (US) albo daje polskie znaki (PL).
            Layout::Us | Layout::PlProgrammer => {
                let plain = Modifiers {
                    ralt: false,
                    ..m.clone()
                };
                Us104Key.map_keycode(code, &plain, HandleControl::Ignore)
            }
        };
        match decoded {
            DecodedKey::Unicode(c) if !c.is_control() => {
                // W układzie DE AltGr daje znak, więc nie jest modyfikatorem Alt.
                Some(KeyInput {
                    key: Key::Char(c),
                    mods,
                })
            }
            _ => None,
        }
    }
}

/// Klawisze, które nie są znakami. Klawiatura numeryczna bez Num Lock
/// działa jak klawisze nawigacyjne.
fn special_key(code: KeyCode, numlock: bool) -> Option<Key> {
    use KeyCode as K;
    Some(match code {
        K::Escape => Key::Escape,
        K::Return | K::NumpadEnter => Key::Enter,
        K::Backspace => Key::Backspace,
        K::Tab => Key::Tab,
        K::ArrowUp => Key::Up,
        K::ArrowDown => Key::Down,
        K::ArrowLeft => Key::Left,
        K::ArrowRight => Key::Right,
        K::Home => Key::Home,
        K::End => Key::End,
        K::PageUp => Key::PageUp,
        K::PageDown => Key::PageDown,
        K::Insert => Key::Insert,
        K::Delete => Key::Delete,
        K::F1 => Key::F(1),
        K::F2 => Key::F(2),
        K::F3 => Key::F(3),
        K::F4 => Key::F(4),
        K::F5 => Key::F(5),
        K::F6 => Key::F(6),
        K::F7 => Key::F(7),
        K::F8 => Key::F(8),
        K::F9 => Key::F(9),
        K::F10 => Key::F(10),
        K::F11 => Key::F(11),
        K::F12 => Key::F(12),
        K::Numpad7 if !numlock => Key::Home,
        K::Numpad8 if !numlock => Key::Up,
        K::Numpad9 if !numlock => Key::PageUp,
        K::Numpad4 if !numlock => Key::Left,
        K::Numpad6 if !numlock => Key::Right,
        K::Numpad1 if !numlock => Key::End,
        K::Numpad2 if !numlock => Key::Down,
        K::Numpad3 if !numlock => Key::PageDown,
        K::Numpad0 if !numlock => Key::Insert,
        K::NumpadPeriod if !numlock => Key::Delete,
        _ => return None,
    })
}

/// Polski układ programisty: prawy Alt + litera.
fn polish_altgr(code: KeyCode, caps: bool) -> Option<char> {
    let (lower, upper) = match code {
        KeyCode::A => ('ą', 'Ą'),
        KeyCode::C => ('ć', 'Ć'),
        KeyCode::E => ('ę', 'Ę'),
        KeyCode::L => ('ł', 'Ł'),
        KeyCode::N => ('ń', 'Ń'),
        KeyCode::O => ('ó', 'Ó'),
        KeyCode::S => ('ś', 'Ś'),
        KeyCode::X => ('ź', 'Ź'),
        KeyCode::Z => ('ż', 'Ż'),
        KeyCode::U => ('€', '€'),
        _ => return None,
    };
    Some(if caps { upper } else { lower })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::vec::Vec;

    fn keys(layout: Layout, bytes: &[u8]) -> Vec<KeyInput> {
        let mut kb = Keyboard::new(layout);
        bytes.iter().filter_map(|&b| kb.process_byte(b)).collect()
    }

    fn chars(layout: Layout, bytes: &[u8]) -> std::string::String {
        keys(layout, bytes)
            .iter()
            .filter_map(|k| match k.key {
                Key::Char(c) => Some(c),
                _ => None,
            })
            .collect()
    }

    // Kody zestawu 2: a=1C c=21 e=24 l=4B o=44 x=22 z=1A y=35, LShift=12,
    // LCtrl=14, LAlt=11, prawy Alt=E0 11, Caps=58, NumLock=77, KP8=75.
    const REL: u8 = 0xF0;

    #[test]
    fn letters_shift_and_caps() {
        assert_eq!(chars(Layout::Us, &[0x1C, REL, 0x1C]), "a");
        assert_eq!(
            chars(Layout::Us, &[0x12, 0x1C, REL, 0x1C, REL, 0x12, 0x1C]),
            "Aa"
        );
        assert_eq!(
            chars(Layout::Us, &[0x58, REL, 0x58, 0x1C, 0x12, 0x1C]),
            "Aa"
        );
    }

    #[test]
    fn polish_programmer_altgr() {
        let altgr = [0xE0, 0x11];
        let mut seq = Vec::from(altgr);
        for code in [0x1C, 0x21, 0x24, 0x4B, 0x31, 0x44, 0x1B, 0x22, 0x1A] {
            seq.extend_from_slice(&[code, REL, code]);
        }
        assert_eq!(chars(Layout::PlProgrammer, &seq), "ąćęłńóśźż");
        // Z Shiftem wielkie litery, i bez modyfikatora Alt na wyjściu.
        let k = keys(Layout::PlProgrammer, &[0x12, 0xE0, 0x11, 0x1C]);
        assert_eq!(
            k[0],
            KeyInput {
                key: Key::Char('Ą'),
                mods: Mods {
                    shift: true,
                    ..Mods::NONE
                }
            }
        );
        // W układzie US prawy Alt to zwykły Alt.
        let k = keys(Layout::Us, &[0xE0, 0x11, 0x1C]);
        assert_eq!(
            k[0],
            KeyInput {
                key: Key::Char('a'),
                mods: Mods {
                    alt: true,
                    ..Mods::NONE
                }
            }
        );
    }

    #[test]
    fn german_layout() {
        assert_eq!(chars(Layout::De, &[0x35, 0x1A]), "zy");
        assert_eq!(chars(Layout::De, &[0xE0, 0x11, 0x15]), "@");
    }

    #[test]
    fn ctrl_and_special_keys() {
        let k = keys(Layout::PlProgrammer, &[0x14, 0x21]);
        assert_eq!(
            k[0],
            KeyInput {
                key: Key::Char('c'),
                mods: Mods {
                    ctrl: true,
                    ..Mods::NONE
                }
            }
        );
        let k = keys(
            Layout::Us,
            &[0xE0, 0x75, 0x05, 0x07, 0x5A, 0x66, 0x76, 0x0D],
        );
        let ks: Vec<Key> = k.iter().map(|k| k.key).collect();
        assert_eq!(
            ks,
            [
                Key::Up,
                Key::F(1),
                Key::F(12),
                Key::Enter,
                Key::Backspace,
                Key::Escape,
                Key::Tab
            ]
        );
    }

    #[test]
    fn numpad_follows_numlock() {
        assert_eq!(chars(Layout::Us, &[0x75]), "8");
        let k = keys(Layout::Us, &[0x77, REL, 0x77, 0x75]);
        assert_eq!(k[0].key, Key::Up);
    }
}
