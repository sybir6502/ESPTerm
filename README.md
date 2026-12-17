# VGA32 Term

**English** | [Polski](README.pl.md)

A smart terminal for the **LILYGO TTGO VGA32 v1.4** board (ESP32 with PSRAM, VGA
output, two PS/2 ports, microSD), written in Rust.

Goals:

- ASCII, UTF‑8 and 8‑bit code pages (CP437, CP852, ISO‑8859‑1/2)
- serial port with any baud rate and frame format
- serial port over Bluetooth (SPP)
- Wi‑Fi, telnet and SSH
- curses-style configuration menu
- predefined sessions stored on the SD card

The on-screen interface (menus, messages) and the log messages are in Polish;
the sections below explain the keys and messages you will see.

## Hardware

| | |
|---|---|
| Board | [LILYGO TTGO VGA32 v1.4 ("FabGL VGA32")](https://lilygo.cc/products/fabgl-vga32): ESP32 module with PSRAM, 4 MB flash, VGA (64 colours), 2× PS/2, microSD, USB (CH9102 converter). Schematic and documentation: [github.com/LilyGO/FabGL](https://github.com/LilyGO/FabGL). |
| Monitor | any VGA monitor that accepts 640×480 @ 60 Hz |
| Keyboard | PS/2 in the keyboard port, or USB through a passive adapter if the keyboard itself supports PS/2 (see below) |
| Serial port | the PS/2 mouse port, 5 V TTL UART (see [Hardware notes](#hardware-notes)) |
| Card | microSD, FAT32 |
| Enclosure | 3D-printable: [`hardware/obudowa`](hardware/obudowa/README.md) |

![Enclosure (OpenSCAD render)](hardware/obudowa/zlozenie.png)

### Tested keyboards

| Keyboard | Connection | Result |
|---|---|---|
| IBM (PS/2) | direct | ✅ works, including Caps/Num Lock LEDs |
| Esperanza (USB, older budget model) | USB→PS/2 adapter | ✅ works |
| HP (USB) | USB→PS/2 adapter | ❌ no PS/2 support, stays silent (log shows "impulsy zegara 0", i.e. zero clock pulses) |

To check your own keyboard, watch the USB console log: for the first 30 s
after start-up the terminal prints a `PS/2: impulsy zegara …` line ("clock
pulses") every 5 s. Zero pulses after plugging the keyboard in means it does
not speak the PS/2 protocol.

Your own photos of the hardware can go in `docs/zdjecia/`.

## Layout

```text
ESPTerm/
├── crates/
│   ├── term-core/   VT100/xterm emulator, no_std + alloc, tested on a PC
│   ├── session/     session model, validation, TOML storage on the SD card
│   ├── vga/         text-mode VGA driver (I2S + DMA) and 8×16 font
│   ├── ps2/         PS/2 keyboard: frame reception, PL/US/DE layouts
│   ├── ui/          terminal screens: session menu, session and settings editors
│   └── ssh/         SSH client (sunset library), tested on a PC against an in-memory server
├── firmware/        ESP32 application (esp-idf-svc, Xtensa toolchain)
├── examples/sdcard/ sample SD card contents
├── hardware/obudowa/ 3D-printable enclosure (OpenSCAD + STL)
└── scripts/         table generators (code pages, font)
```

Hardware-independent code lives in `crates/` and is tested on an ordinary PC.
The firmware only connects it to the hardware.

## Tests (on a PC)

```bash
cargo test
```

Hardware code (I2S registers, interrupts) can only be checked by the compiler
on a PC:

```bash
cargo check -p vga -p ps2 --features vga/hw,ps2/hw
```

Screen preview rendered with the same function the VGA interrupt uses:

```bash
cargo run -p vga --example preview -- preview.ppm
```

![Screen preview](docs/podglad-ekranu.png)

## Building the firmware

One-time setup of the Rust toolchain for Xtensa and the tools:

```bash
cargo install espup ldproxy espflash
```

```bash
espup install
```

```bash
. ~/export-esp.sh
```

Build and flash (the first build downloads ESP-IDF, which takes a while):

```bash
cd firmware && cargo run --release
```

## Session menu

![Session menu](docs/menu.png)

At start-up the terminal shows the sessions from the SD card plus a built-in
UART 115200 8N1 session. Use the arrows and Enter; digits 1–9 start a session
directly. **F12** during a session returns to the menu. If a session ends with
an error, the menu shows its description. The session named in `autostart`
starts after 5 s unless you press any key.

### Editing sessions and settings

![Session editor](docs/edytor.png)

In the menu:

| Key | Action |
|---|---|
| **E** | edit the selected session (on the built-in session: create a new session based on it) |
| **N** | new session |
| **D** / Delete | delete the session (confirm with **T**, Polish for "yes") |
| **U** | settings: keyboard layout, autostart, network host name, Wi-Fi networks |

In the editor: **↑↓** select a field, **←→** pick a value from the list (e.g.
standard UART speeds, parity, encoding), **Enter** or any character starts
typing a value (e.g. a non-standard speed), **Del** clears the field, **F2**
saves, **Esc** leaves (with unsaved changes it asks: **T** save, **N**
discard). Invalid values are rejected immediately, and on save the cursor jumps
to the field with the error. Changes are written to the SD card; the file is
rewritten from scratch, so hand-written comments in it are lost.

Editing also works from the USB console (`espflash monitor`): F2 is `ESC O Q`,
which most terminals send by themselves.

## SD card

Copy the `examples/sdcard/vga32term` directory to the root of the card
(FAT32). Each session is a separate file in `sessions/`:

```toml
name = "Router Cisco (konsola)"

[terminal]                    # all fields optional
encoding = "utf8"             # or { legacy = "cp852" } / "iso-8859-2" / "cp437" / "ascii"
term_type = "xterm"
local_echo = false
implicit_cr = false           # a received LF acts as CR+LF
enter = "cr"                  # cr | cr-lf | lf
backspace = "del"             # del | bs
scrollback = 1000

[transport]
kind = "serial"               # serial | bluetooth | telnet | ssh
baud = 9600
data_bits = 8
parity = "none"               # none | even | odd
stop_bits = "1"               # "1" | "1.5" | "2"
flow = "none"                 # none | rts-cts | xon-xoff
```

More examples (SSH, Bluetooth, legacy encodings) are in `examples/sdcard`.

A Bluetooth session has two modes (`role`):

- `client`: the terminal connects to the device at `address`, e.g. an HC-05
  module built into a device; `pin` is the pairing PIN (default `1234`);
- `server`: the terminal is visible as a serial port named `device_name` and
  waits for a phone or computer to connect.

The `autostart` field in `config.toml` (session file name without `.toml`)
selects the session started automatically 5 s after power-on.

### SSH

```toml
name = "Home server (SSH)"

[transport]
kind = "ssh"
host = "192.168.1.10"         # IP address or name (DNS)
port = 22
user = "admin"
auth = { method = "password" } # or { method = "key", file = "id_ed25519" }
keepalive_secs = 60           # 0 = no keepalive
# host_key = "SHA256:..."     # stored automatically on first connection
```

Wi-Fi networks are listed in `config.toml` (tried in order; visible ones
first):

```toml
[[wifi]]
ssid = "MyNetwork"
password = "secret"
```

- **Password**: never stored on the card; the terminal asks for it on every
  connection (shown as asterisks, Esc cancels).
- **Key**: an OpenSSH-format file in `vga32term/keys/` on the card, without a
  passphrase (Ed25519, ECDSA P-256 or RSA). New key:
  `ssh-keygen -t ed25519 -N "" -f id_ed25519`, then append `id_ed25519.pub`
  to `~/.ssh/authorized_keys` on the server. Remove a passphrase with
  `ssh-keygen -p -N "" -f file`.
- **Host key**: on the first connection its fingerprint is saved to
  `host_key` in the session file (the file is rewritten, so comments are lost).
  If the server later presents a different key, the connection is refused;
  if the change is intended (e.g. the server was reinstalled), remove
  `host_key` from the file or clear it in the editor.

## Status and plan

| Stage | Scope | Status |
|---|---|---|
| 0 | VT100/xterm emulator, UTF-8 and code pages, key encoding, session format, SD storage | ✅ done and tested on a PC |
| 0 | Firmware skeleton: SD mounting, session selection, UART, session loop | ✅ works on the board |
| 1 | VGA driver (I2S + DMA, 640×480, 80×30 text mode) and 8×16 font with Polish characters | ✅ stable picture on the board |
| 1 | PS/2 keyboard with PL (programmer's), US and DE layouts; Caps/Num Lock LEDs | ✅ works on the board (including Polish characters) |
| 2 | Session menu, autostart | ✅ works on the board |
| 2 | Editing sessions and settings in the menu | ⚠️ tested on a PC, awaiting a test on the board |
| 3 | Wi-Fi and SSH (`sunset`): password, key, host key pinning | ✅ works on the board (password login) |
| 3 | Telnet | ⏳ |
| 4 | Bluetooth SPP: client (e.g. HC-05) and server (phone, PC) | ⚠️ written, awaiting a test on the board |

The USB console (`espflash monitor`) works alongside the PS/2 keyboard:
characters typed there also go to the link. If the VGA driver fails to start,
changed screen lines are printed to the console instead.

Local shortcuts: **Shift+PgUp / Shift+PgDn** scroll the history.

## How the picture is generated

There is no frame buffer (640×480 bytes would not fit in fast RAM). DMA sends
lines through I2S1 from a ring of 32 lines, and an interrupt every 8 lines
renders further lines from the 80×30 character buffer ahead of time, so a
single late interrupt does not corrupt the picture. The 25.175 MHz pixel clock
comes from the APLL. Each pixel byte is RGB222 + HSYNC + VSYNC, as in FabGL for
this board. The interrupt runs on core 1; Wi-Fi, Bluetooth and the keyboard
run on core 0.

Internal memory: about 10 KB for the character buffer, 20 KB for the line
ring and 12 KB for DMA descriptors. The font (714 glyphs) takes 11 KB of flash.

## Licences

Code: MIT (`LICENSE` file). The "ESPTerm 8x16" font in `crates/vga` is a
subset of [Terminus Font](https://terminus-font.sourceforge.net/) (Copyright ©
2020 Dimitar Toshkov Zhekov) under the SIL Open Font License 1.1
(`crates/vga/font/OFL.txt`). Generator: `scripts/gen_font.py`.

## Hardware notes

- Pins are defined in `firmware/src/board.rs`. The external serial port is the
  PS/2 mouse port (no mouse is used). The lines go through the board's level
  shifters, so the port carries a 5 V TTL UART:

  | Mini-DIN 6 pin | PS/2 signal | UART | GPIO |
  |---|---|---|---|
  | 1 | DATA | RX (terminal input) | 27 |
  | 5 | CLK | TX (terminal output) | 26 |
  | 3 | GND | ground | – |
  | 4 | +5 V | power for an adapter | – |

  For RS-232 a MAX232 adapter powered from pin 4 is enough; 3.3 V TTL devices
  need a divider or level shifter on the TX line. TX is open-drain with a
  22 kΩ pull-up, so above 115200 baud add a ~4.7 kΩ pull-up to 5 V in the
  adapter.
- A USB keyboard works through a passive PS/2 adapter only if the keyboard
  itself supports PS/2 ("dual-mode" keyboards). At start-up the terminal sends
  it a RESET command, which many such keyboards wait for; the log then shows
  "PS/2: klawiatura gotowa" ("keyboard ready"). Caps/Num Lock LEDs are
  driven by the terminal.
- Bluetooth Classic and Wi-Fi share one radio. Both stacks start only with the
  first session that needs them and then run together (the ESP32 time-shares
  the radio). If memory runs short, restart the board before an SSH session
  that follows a Bluetooth session.
