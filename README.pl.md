# VGA32 Term

[English](README.md) | **Polski**

Smart terminal na płytce **LILYGO TTGO VGA32 v1.4** (ESP32 z PSRAM, wyjście VGA,
dwa gniazda PS/2, microSD), napisany w Rust.

Docelowe funkcje:

- ASCII, UTF‑8 i 8‑bitowe strony kodowe (CP437, CP852, ISO‑8859‑1/2)
- port szeregowy z dowolną prędkością i formatem ramki
- port szeregowy przez Bluetooth (SPP)
- Wi‑Fi, telnet i SSH
- menu konfiguracyjne w stylu curses
- predefiniowane sesje zapisane na karcie SD

## Sprzęt

| | |
|---|---|
| Płytka | [LILYGO TTGO VGA32 v1.4 („FabGL VGA32”)](https://lilygo.cc/products/fabgl-vga32): moduł ESP32 z PSRAM, 4 MB flash, VGA (64 kolory), 2× PS/2, microSD, USB (konwerter CH9102). Schemat i dokumentacja: [github.com/LilyGO/FabGL](https://github.com/LilyGO/FabGL). |
| Monitor | dowolny VGA przyjmujący 640×480 @ 60 Hz |
| Klawiatura | PS/2 w gnieździe klawiatury albo USB przez pasywną przejściówkę, jeśli sama obsługuje PS/2 (zob. niżej) |
| Port szeregowy | gniazdo PS/2 myszy, UART TTL 5 V (zob. [Uwagi sprzętowe](#uwagi-sprzętowe)) |
| Karta | microSD, FAT32 |
| Obudowa | do druku 3D: [`hardware/obudowa`](hardware/obudowa/README.md) |

![Obudowa (render z OpenSCAD)](hardware/obudowa/zlozenie.png)

### Sprawdzone klawiatury

| Klawiatura | Podłączenie | Wynik |
|---|---|---|
| IBM (PS/2) | bezpośrednio | ✅ działa, lampki Caps/Num Lock też |
| Esperanza (USB, starszy tani model) | przejściówka USB→PS/2 | ✅ działa |
| HP (USB) | przejściówka USB→PS/2 | ❌ nie obsługuje PS/2, milczy (w logu „impulsy zegara 0”) |

Własną klawiaturę sprawdzisz w logu z konsoli USB: przez pierwsze 30 s po
starcie terminal co 5 s wypisuje wiersz `PS/2: impulsy zegara …`. Zero
impulsów po podłączeniu oznacza, że klawiatura nie mówi protokołem PS/2.

Zdjęcia sprzętu w działaniu (własne) można dodawać do `docs/zdjecia/`.

## Struktura

```text
ESPTerm/
├── crates/
│   ├── term-core/   emulator VT100/xterm, no_std + alloc, testowany na PC
│   ├── session/     model sesji, walidacja, zapis TOML na karcie SD
│   ├── vga/         sterownik VGA w trybie tekstowym (I2S + DMA) i font 8×16
│   ├── ps2/         klawiatura PS/2: odbiór ramek, układy PL/US/DE
│   ├── ui/          ekrany terminala: menu sesji, edytory sesji i ustawień
│   └── ssh/         klient SSH (biblioteka sunset), testowany na PC z serwerem w pamięci
├── firmware/        aplikacja dla ESP32 (esp-idf-svc, toolchain Xtensa)
├── examples/sdcard/ przykładowa zawartość karty SD
├── hardware/obudowa/ obudowa do druku 3D (OpenSCAD + STL)
└── scripts/         generatory tabel (strony kodowe)
```

Kod niezależny od sprzętu leży w `crates/` i jest testowany na zwykłym PC.
Firmware tylko łączy go ze sprzętem.

## Testy (na PC)

```bash
cargo test
```

Kod sprzętowy (rejestry I2S, przerwania) da się na PC tylko sprawdzić
kompilatorem:

```bash
cargo check -p vga -p ps2 --features vga/hw,ps2/hw
```

Podgląd ekranu renderowany tą samą funkcją, której używa przerwanie VGA:

```bash
cargo run -p vga --example preview -- podglad.ppm
```

![Podgląd ekranu](docs/podglad-ekranu.png)

## Budowanie firmware

Jednorazowo trzeba zainstalować toolchain Rust dla Xtensa i narzędzia:

```bash
cargo install espup ldproxy espflash
```

```bash
espup install
```

```bash
. ~/export-esp.sh
```

Budowanie i wgrywanie (pierwszy build pobiera ESP-IDF, co trwa kilkanaście minut):

```bash
cd firmware && cargo run --release
```

## Menu sesji

![Menu wyboru sesji](docs/menu.png)

Po włączeniu terminal pokazuje listę sesji z karty SD i wbudowaną sesję
UART 115200 8N1. Sterowanie: strzałki i Enter, cyfry 1–9 od razu uruchamiają
sesję. **F12** w trakcie sesji wraca do menu. Jeśli sesja zakończy się
błędem, menu pokazuje jego opis. Sesja wskazana w `autostart` uruchamia się
po 5 s, chyba że wciśniesz dowolny klawisz.

### Edycja sesji i ustawień

![Edytor sesji](docs/edytor.png)

W menu:

| Klawisz | Działanie |
|---|---|
| **E** | edycja wybranej sesji (na sesji wbudowanej: nowa sesja na jej wzór) |
| **N** | nowa sesja |
| **D** / Delete | usunięcie sesji (z potwierdzeniem: **T**) |
| **U** | ustawienia: układ klawiatury, autostart, nazwa w sieci, sieci Wi-Fi |

W edytorze: **↑↓** wybór pola, **←→** zmiana wartości z listy (np. typowe
prędkości UART, parzystość, kodowanie), **Enter** albo dowolny znak zaczyna
wpisywanie wartości (np. niestandardowej prędkości), **Del** czyści pole,
**F2** zapisuje, **Esc** wychodzi (przy zmianach pyta: **T** zapisz, **N**
porzuć). Błędne wartości są odrzucane od razu, a przy zapisie kursor
przeskakuje do pola z błędem. Zmiany trafiają na kartę SD; zapis układa plik
od nowa, więc giną z niego ręcznie dopisane komentarze.

Z konsoli USB (`espflash monitor`) też da się edytować: F2 to `ESC O Q`,
większość terminali wysyła to same.

## Karta SD

Skopiuj katalog `examples/sdcard/vga32term` do katalogu głównego karty (FAT32).
Każda sesja to osobny plik w `sessions/`:

```toml
name = "Router Cisco (konsola)"

[terminal]                    # wszystkie pola opcjonalne
encoding = "utf8"             # albo { legacy = "cp852" } / "iso-8859-2" / "cp437" / "ascii"
term_type = "xterm"
local_echo = false
implicit_cr = false           # odebrany LF działa jak CR+LF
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

Pozostałe przykłady (SSH, Bluetooth, starsze kodowania) są w `examples/sdcard`.

Sesja Bluetooth ma dwa tryby (`role`):

- `client`: terminal łączy się z urządzeniem o adresie `address`, np. z modułem
  HC-05 wbudowanym w urządzenie; `pin` to PIN parowania (domyślnie `1234`);
- `server`: terminal jest widoczny jako port szeregowy o nazwie `device_name`
  i czeka, aż połączy się z nim telefon albo komputer.

Pole `autostart` w `config.toml` (nazwa pliku sesji bez `.toml`) wybiera
sesję uruchamianą automatycznie po 5 s od włączenia.

### SSH

```toml
name = "Serwer domowy (SSH)"

[transport]
kind = "ssh"
host = "192.168.1.10"         # adres IP albo nazwa (DNS)
port = 22
user = "admin"
auth = { method = "password" } # albo { method = "key", file = "id_ed25519" }
keepalive_secs = 60           # 0 = bez podtrzymywania
# host_key = "SHA256:..."     # zapisywany automatycznie przy pierwszym połączeniu
```

Sieci Wi-Fi są w `config.toml` (próbowane po kolei; najpierw te, które widać):

```toml
[[wifi]]
ssid = "MojaSiec"
password = "haslo"
```

- **Hasło** nie jest zapisywane na karcie: terminal pyta o nie przy każdym
  połączeniu (gwiazdki na ekranie, Esc anuluje).
- **Klucz**: plik w formacie OpenSSH w katalogu `vga32term/keys/` na karcie,
  bez hasła (Ed25519, ECDSA P-256 albo RSA). Nowy klucz:
  `ssh-keygen -t ed25519 -N "" -f id_ed25519`, potem `id_ed25519.pub` dopisz
  do `~/.ssh/authorized_keys` na serwerze. Klucz z hasłem zdejmiesz poleceniem
  `ssh-keygen -p -N "" -f plik`.
- **Klucz serwera**: przy pierwszym połączeniu jego odcisk trafia do pola
  `host_key` w pliku sesji (plik jest zapisywany od nowa, więc znikają z niego
  komentarze). Jeśli później serwer przedstawi inny klucz, połączenie zostanie
  przerwane; gdy zmiana jest zamierzona (np. reinstalacja serwera), usuń
  `host_key` z pliku.

## Stan i plan

| Etap | Zakres | Stan |
|---|---|---|
| 0 | Emulator VT100/xterm, UTF-8 i strony kodowe, kodowanie klawiszy, format sesji, zapis na SD | ✅ gotowe i przetestowane na PC |
| 0 | Szkielet firmware: montowanie SD, wybór sesji, UART, pętla sesji | ✅ działa na płytce |
| 1 | Sterownik VGA (I2S + DMA, 640×480, tryb tekstowy 80×30) i font 8×16 z polskimi znakami | ✅ stabilny obraz na płytce |
| 1 | Klawiatura PS/2 z układami PL (programisty), US, DE; lampki Caps/Num Lock | ✅ działa na płytce (także polskie znaki) |
| 2 | Menu wyboru sesji, autostart | ✅ działa na płytce |
| 2 | Edycja sesji i ustawień w menu | ⚠️ przetestowane na PC, czeka na test na płytce |
| 3 | Wi-Fi i SSH (`sunset`): hasło, klucz, zapamiętywanie klucza serwera | ✅ działa na płytce (logowanie hasłem) |
| 3 | Telnet | ⏳ |
| 4 | Bluetooth SPP: klient (np. HC-05) i serwer (telefon, PC) | ⚠️ napisane, czeka na test na płytce |

Konsola USB (`espflash monitor`) działa równolegle z klawiaturą PS/2: wpisane
w niej znaki też idą na łącze. Gdy sterownik VGA się nie uruchomi, zmienione
wiersze ekranu są wypisywane w konsoli.

Skróty lokalne: **Shift+PgUp / Shift+PgDn** przewijają historię.

## Jak działa obraz

Nie ma bufora ramki (640×480 bajtów nie zmieściłoby się w szybkim RAM).
DMA wysyła przez I2S1 kolejne linie z pierścienia 32 linii, a przerwanie co
8 linii dorysowuje kolejne linie z bufora znaków 80×30 (z wyprzedzeniem,
więc pojedyncze opóźnione przerwanie nie psuje obrazu). Zegar pikseli 25,175 MHz
pochodzi z APLL. Bajt piksela to RGB222 + HSYNC + VSYNC, tak jak w FabGL dla
tej płytki. Przerwanie działa na rdzeniu 1, a Wi-Fi, Bluetooth i klawiatura
na rdzeniu 0.

Pamięć wewnętrzna: około 10 KB na bufor znaków, 20 KB na pierścień linii
i 12 KB na deskryptory DMA. Font (714 znaków) zajmuje 11 KB flasha.

## Licencje

Kod: MIT (plik `LICENSE`). Font „ESPTerm 8x16” w `crates/vga` to wycinek
[Terminus Font](https://terminus-font.sourceforge.net/) (Copyright © 2020
Dimitar Toshkov Zhekov) na licencji SIL Open Font License 1.1
(`crates/vga/font/OFL.txt`). Generator: `scripts/gen_font.py`.

## Uwagi sprzętowe

- Piny są w `firmware/src/board.rs`. Zewnętrzny port szeregowy to gniazdo
  PS/2 myszy (mysz nie jest używana). Linie przechodzą przez konwertery
  poziomów płytki, więc w gnieździe jest UART TTL 5 V:

  | Pin mini-DIN 6 | Sygnał PS/2 | UART | GPIO |
  |---|---|---|---|
  | 1 | DATA | RX (wejście terminala) | 27 |
  | 5 | CLK | TX (wyjście terminala) | 26 |
  | 3 | GND | masa | – |
  | 4 | +5 V | zasilanie przejściówki | – |

  Do RS-232 wystarczy przejściówka z MAX232 zasilanym z pinu 4; do urządzeń
  TTL 3,3 V trzeba dzielnika lub konwertera na linii TX. Wyjście TX to otwarty
  dren z podciągnięciem 22 kΩ, więc powyżej 115200 Bd dodaj w przejściówce
  podciągnięcie ok. 4,7 kΩ do 5 V.
- Klawiatura USB działa przez pasywną przejściówkę na PS/2 tylko wtedy, gdy
  sama obsługuje PS/2 (klawiatury „dwutrybowe”). Terminal wysyła jej przy
  starcie polecenie RESET, na które wiele takich klawiatur czeka; w logu
  widać wtedy „PS/2: klawiatura gotowa”. Lampki Caps/Num Lock są sterowane.
- Bluetooth Classic i Wi-Fi dzielą jedno radio. Oba stosy startują dopiero
  przy pierwszej sesji, która ich potrzebuje, i potem działają razem (ESP32
  przełącza radio między nimi). Gdy zabraknie pamięci, zrestartuj płytkę przed
  sesją SSH po sesji Bluetooth.
