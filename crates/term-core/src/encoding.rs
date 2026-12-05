//! Kodowanie znaków na łączu: UTF-8 albo 8-bitowa strona kodowa.

use crate::codepage_tables as t;

/// 8-bitowa strona kodowa dla starszych urządzeń.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "serde", serde(rename_all = "kebab-case"))]
pub enum Codepage {
    /// Czyste 7-bitowe ASCII. Bajty ≥ 0x80 są pokazywane jako `?`.
    Ascii,
    /// IBM PC / MS-DOS (znaki ramek, US).
    Cp437,
    /// MS-DOS Latin-2 (polskie znaki w DOS).
    Cp852,
    /// ISO-8859-1 (Latin-1).
    #[cfg_attr(feature = "serde", serde(rename = "iso-8859-1"))]
    Iso8859_1,
    /// ISO-8859-2 (Latin-2, polskie znaki w starszych Uniksach).
    #[cfg_attr(feature = "serde", serde(rename = "iso-8859-2"))]
    Iso8859_2,
}

impl Codepage {
    pub const ALL: [Codepage; 5] = [
        Codepage::Ascii,
        Codepage::Cp437,
        Codepage::Cp852,
        Codepage::Iso8859_1,
        Codepage::Iso8859_2,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Codepage::Ascii => "ASCII",
            Codepage::Cp437 => "CP437",
            Codepage::Cp852 => "CP852",
            Codepage::Iso8859_1 => "ISO-8859-1",
            Codepage::Iso8859_2 => "ISO-8859-2",
        }
    }

    fn table(self) -> Option<&'static [char; 128]> {
        match self {
            Codepage::Ascii => None,
            Codepage::Cp437 => Some(&t::CP437),
            Codepage::Cp852 => Some(&t::CP852),
            Codepage::Iso8859_1 => Some(&t::ISO_8859_1),
            Codepage::Iso8859_2 => Some(&t::ISO_8859_2),
        }
    }

    /// Bajt ze strony kodowej na znak Unicode. `None`, gdy bajt nie ma
    /// znaku drukowalnego (np. kody C1 w ISO-8859).
    pub fn decode(self, b: u8) -> Option<char> {
        if b < 0x80 {
            return Some(b as char);
        }
        match self.table() {
            None => Some('?'),
            Some(t) => match t[(b - 0x80) as usize] {
                '\0' => None,
                c => Some(c),
            },
        }
    }

    /// Znak Unicode na bajt strony kodowej. `None`, gdy znaku nie da się zapisać.
    pub fn encode(self, c: char) -> Option<u8> {
        if (c as u32) < 0x80 {
            return Some(c as u8);
        }
        let t = self.table()?;
        t.iter().position(|&x| x == c).map(|i| 0x80 + i as u8)
    }
}

/// Sposób kodowania znaków w danej sesji.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "serde", serde(rename_all = "kebab-case"))]
pub enum Encoding {
    #[default]
    Utf8,
    Legacy(Codepage),
}

impl Encoding {
    /// Koduje znak do bufora wyjściowego (klawiatura → łącze).
    pub fn encode_char(self, c: char, out: &mut alloc::vec::Vec<u8>) {
        match self {
            Encoding::Utf8 => {
                let mut buf = [0u8; 4];
                out.extend_from_slice(c.encode_utf8(&mut buf).as_bytes());
            }
            Encoding::Legacy(cp) => out.push(cp.encode(c).unwrap_or(b'?')),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn polish_letters_roundtrip() {
        for cp in [Codepage::Cp852, Codepage::Iso8859_2] {
            for c in "ąćęłńóśźżĄĆĘŁŃÓŚŹŻ".chars() {
                let b = cp
                    .encode(c)
                    .unwrap_or_else(|| panic!("{c} w {}", cp.name()));
                assert_eq!(cp.decode(b), Some(c));
            }
        }
        assert_eq!(Codepage::Iso8859_2.encode('ą'), Some(0xB1));
        assert_eq!(Codepage::Cp852.encode('ą'), Some(0xA5));
    }

    #[test]
    fn cp437_box_drawing() {
        assert_eq!(Codepage::Cp437.decode(0xC9), Some('╔'));
        assert_eq!(Codepage::Cp437.decode(0xDB), Some('█'));
    }

    #[test]
    fn iso_c1_is_unmapped() {
        assert_eq!(Codepage::Iso8859_1.decode(0x85), None);
        assert_eq!(Codepage::Ascii.decode(0xE9), Some('?'));
    }
}
