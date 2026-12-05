#!/usr/bin/env python3
"""Generuje crates/vga/src/font_data.rs z pliku BDF fontu Terminus (ter-u16n.bdf).

Użycie: python3 -I scripts/gen_font.py ŚCIEŻKA/ter-u16n.bdf > crates/vga/src/font_data.rs

Font wynikowy to wycinek Terminus Font (SIL OFL 1.1). Zgodnie z licencją
nie nosi nazwy „Terminus”; nazywa się „ESPTerm 8x16”.
"""
import sys

W, H = 8, 16


def wanted():
    cps = set(range(0x20, 0x7F))                 # ASCII
    cps |= set(range(0xA0, 0x180))               # Latin-1 + Latin Extended-A (PL, CZ, SK, HU, ...)
    for cp in ("cp437", "cp852", "iso8859-2"):   # strony kodowe obsługiwane przez term-core
        for b in range(0x80, 0x100):
            try:
                cps.add(ord(bytes([b]).decode(cp)))
            except UnicodeDecodeError:
                pass
    cps |= set(range(0x2500, 0x25A0))            # ramki i bloki
    cps |= set(range(0x25A0, 0x2600))            # kształty geometryczne
    cps |= set(range(0x2190, 0x2196))            # strzałki
    cps |= set(range(0x2010, 0x2028))            # myślniki, cudzysłowy, wielokropek, punktory
    cps |= set(range(0x0391, 0x03CA))            # greka
    cps |= set(range(0x0400, 0x0460))            # cyrylica
    cps |= set(range(0x2660, 0x2668))            # kolory kart
    cps |= {0x20AC, 0x2122, 0x2116, 0x2030, 0x2039, 0x203A, 0x203C, 0x2022,
            0x2219, 0x221A, 0x221E, 0x2248, 0x2260, 0x2261, 0x2264, 0x2265,
            0x2302, 0x2310, 0x2320, 0x2321, 0x263A, 0x263B, 0x263C, 0x2640,
            0x2642, 0x266A, 0x266B, 0x2713, 0x2717, 0xFFFD,
            # znaki semigraficzne DEC (ESC ( 0)
            0x23BA, 0x23BB, 0x23BC, 0x23BD, 0x2409, 0x240A, 0x240B, 0x240C,
            0x240D, 0x2424, 0x03C0, 0x25C6}
    # Kody sterujące C1 nie są znakami do narysowania.
    return {c for c in cps if not 0x80 <= c <= 0x9F}


def parse_bdf(path):
    glyphs, ascent = {}, None
    with open(path, encoding="latin-1") as f:
        lines = iter(f.read().splitlines())
    for line in lines:
        if line.startswith("FONT_ASCENT"):
            ascent = int(line.split()[1])
        if not line.startswith("STARTCHAR"):
            continue
        enc, bbx, rows = None, None, []
        for line in lines:
            if line.startswith("ENCODING"):
                enc = int(line.split()[1])
            elif line.startswith("BBX"):
                bbx = tuple(int(v) for v in line.split()[1:5])
            elif line.startswith("BITMAP"):
                for line in lines:
                    if line.startswith("ENDCHAR"):
                        break
                    rows.append(int(line, 16))
                break
        w, h, xo, yo = bbx
        if w > W:
            raise SystemExit(f"glif U+{enc:04X} szerszy niż {W}")
        nbytes = (w + 7) // 8
        cell = [0] * H
        top = ascent - (yo + h)
        for i, r in enumerate(rows):
            y = top + i
            if 0 <= y < H:
                v = r >> (nbytes * 8 - 8) if nbytes > 1 else r
                cell[y] = (v >> xo) & 0xFF
        glyphs[enc] = cell
    return glyphs


def main():
    glyphs = parse_bdf(sys.argv[1])
    cps = sorted(c for c in wanted() if c in glyphs)
    missing = sorted(c for c in wanted() if c not in glyphs)
    # ASCII na początku, w kolejności, żeby indeks = kod - 0x20 (szybka ścieżka).
    ascii_ = list(range(0x20, 0x7F))
    assert all(c in glyphs for c in ascii_)
    rest = [c for c in cps if c not in ascii_]
    order = ascii_ + rest
    out = []
    out.append("// Wygenerowane przez scripts/gen_font.py. Nie edytować ręcznie.")
    out.append("//")
    out.append("// ESPTerm 8x16: wycinek Terminus Font, Copyright (C) 2020 Dimitar Toshkov Zhekov.")
    out.append("// Licencja: SIL Open Font License 1.1 (crates/vga/font/OFL.txt).")
    out.append(f"// Glifów: {len(order)}. Brakujące w źródle: {', '.join('U+%04X' % c for c in missing) or 'brak'}")
    out.append("")
    out.append(f"pub const GLYPH_COUNT: usize = {len(order)};")
    out.append("pub const ASCII_FIRST: u32 = 0x20;")
    out.append(f"pub const ASCII_COUNT: usize = {len(ascii_)};")
    out.append("")
    out.append("/// Kody znaków spoza ASCII, rosnąco; glif `ASCII_COUNT + i` odpowiada `EXTRA_CODEPOINTS[i]`.")
    out.append(f"pub static EXTRA_CODEPOINTS: [u32; {len(rest)}] = [")
    for i in range(0, len(rest), 10):
        out.append("    " + " ".join("0x%04X," % c for c in rest[i:i + 10]))
    out.append("];")
    out.append("")
    out.append("/// Bitmapy: 16 bajtów na glif, bit 7 = lewy piksel.")
    # Na ESP32 bitmapy idą do wewnętrznego RAM: czyta je przerwanie VGA
    # przy każdej linii, a odczyt z flasha przez cache jest za wolny.
    out.append('#[cfg_attr(feature = "hw", link_section = ".dram1.espterm_glyphs")]')
    out.append(f"pub static GLYPHS: [u8; {len(order) * H}] = [")
    for c in order:
        out.append("    " + " ".join("0x%02X," % b for b in glyphs[c]) + f" // U+{c:04X}")
    out.append("];")
    print("\n".join(out))
    print(f"glifów: {len(order)}, brakuje: {len(missing)}", file=sys.stderr)


main()
