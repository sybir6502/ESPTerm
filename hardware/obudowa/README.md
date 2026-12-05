# Obudowa ESPTerm dla TTGO VGA32 v1.4

Dwuczęściowa obudowa drukowana w 3D. Spód i pokrywa łączą się na zakładkę
z czterema małymi zatrzaskami, więc nie trzeba śrub.

![Złożenie](zlozenie.png)

| Plik | Zawartość |
|---|---|
| `spod.stl` | spód, gotowy do druku (dnem na stole) |
| `pokrywa.stl` | pokrywa, odwrócona sufitem na stół |
| `obie-czesci.stl` | obie części obok siebie na jednym stole |
| `obudowa.scad` | parametryczne źródło (OpenSCAD) |

Wymiary zewnętrzne: ok. 67 × 37,7 × 24,6 mm.

## Otwory

- **VGA**: wycięcie na kołnierz „D” i otwory na słupki sześciokątne, więc
  słupków nie trzeba wykręcać, a wtyk monitora przykręca się normalnie.
- **PS/2**: jeden wspólny owalny otwór na oba gniazda (klawiatura i mysz).
- **Gniazdo audio**, **micro-USB** (zasilanie, programowanie) i **microSD**
  z wgłębieniem na palec.
- **RST** i **IO36**: otwory Ø3 mm w pokrywie, przyciski wciska się spinaczem
  albo wykałaczką.
- **Port szeregowy** jest w gnieździe PS/2 myszy, więc wychodzi przez wspólny
  otwór PS/2. Szczelina na przewody lutowane do J2 (z uchwytem na opaskę
  w pokrywie) jest w modelu, ale domyślnie wyłączona: `serial_wires = true`
  ją włącza.

## Przed drukiem: zmierz swoją płytkę

Położenia elementów odczytałem ze zdjęcia producenta (dokładność ok. ±0,5 mm),
a wysokości złączy pod płytką oszacowałem. Zmierz suwmiarką i popraw
w `obudowa.scad` parametry oznaczone `ZMIERZ`:

| Parametr | Co zmierzyć |
|---|---|
| `under_h` | od spodu płytki do najniższego punktu gniazd PS/2 i VGA |
| `vga_z` | od spodu płytki do środka kołnierza VGA (wartość ujemna) |
| `vga_flange_x` | o ile kołnierz VGA wystaje przed krawędź płytki (ujemna = wystaje) |
| `ps2_z` | od spodu płytki do środka gniazd PS/2 (ujemna) |
| `jack_z` | od spodu płytki do środka gniazda audio (ujemna) |

Najprościej wydrukować najpierw sam spód z niską wysokością warstwy
i przymierzyć płytkę. Luzy zmienia się parametrami `clr` (wokół płytki)
i `fit` (w zakładce).

Generowanie STL po zmianach (OpenSCAD 2021.01 lub nowszy):

```bash
openscad -D 'part="base"' -o spod.stl obudowa.scad
```

```bash
openscad -D 'part="lid"' -o pokrywa.stl obudowa.scad
```

W GUI OpenSCAD `part="assembly"` pokazuje złożenie z uproszczoną płytką.

## Druk

- PLA lub PETG, warstwa 0,2 mm, 3 obrysy, wypełnienie 20%.
- Bez podpór: duże otwory boczne mają zaokrąglone górne krawędzie i dadzą
  się wydrukować mostkiem. Jeśli otwór PS/2 zwisa, włącz podpory tylko
  dla niego.
- Napis „ESPTerm” jest wgłębiony w suficie pokrywy, więc drukuje się od
  strony stołu. Bez napisu: `label = ""`.
- W dnie są płytkie wgłębienia na gumowe nóżki 8 mm (`feet = false`
  je wyłącza).

## Montaż

1. Włóż płytkę do spodu złączami VGA i PS/2 w dół: kołnierz VGA wchodzi
   w otwór w ściance, a krawędzie płytki opierają się na podpórkach.
2. Nałóż pokrywę i dociśnij do zatrzaśnięcia. Kołki w pokrywie dociskają
   płytkę z góry.

## Port szeregowy w gnieździe myszy

Linie portu myszy przechodzą na płytce przez konwertery poziomów
z podciągnięciem 22 kΩ do 5 V, więc w gnieździe jest UART TTL 5 V:

| Pin mini-DIN 6 | Sygnał PS/2 | UART | GPIO |
|---|---|---|---|
| 1 | DATA | RX (wejście terminala) | 27 |
| 5 | CLK | TX (wyjście terminala) | 26 |
| 3 | GND | masa | – |
| 4 | +5 V | zasilanie przejściówki | – |

Przejściówkę (wtyk mini-DIN 6, np. z kabla starej myszy, i MAX232 albo
gotowy moduł RS-232 zasilany z pinu 4) można zamknąć w małej osobnej
obudowie na kablu. Przy prędkościach powyżej 115200 Bd dodaj w niej
podciągnięcie ok. 4,7 kΩ do 5 V na linii TX (pin 5).
