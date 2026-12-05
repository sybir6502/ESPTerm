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
- **Przewody portu szeregowego**: szczelina 6 × 4 mm w ściance od strony
  micro-USB, tuż przy złączu J2 (IO34, IO39, GND, 3V3, IO2, IO12–14). Pod
  sufitem pokrywy jest uchwyt na małą opaskę zaciskową, który odciąża luty.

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

1. Przylutuj przewody portu szeregowego do J2 (albo do innego pinu, patrz
   niżej) i przeprowadź je przez szczelinę.
2. Włóż płytkę do spodu złączami VGA i PS/2 w dół: kołnierz VGA wchodzi
   w otwór w ściance, a krawędzie płytki opierają się na podpórkach.
3. Zepnij przewody opaską na uchwycie w pokrywie.
4. Nałóż pokrywę i dociśnij do zatrzaśnięcia. Kołki w pokrywie dociskają
   płytkę z góry.

## Uwaga o pinach portu szeregowego

Na J2 jest wolne wejście **IO34** (RX), GND i 3V3, ale nie ma tam wolnego
wyjścia: IO2, IO12, IO13 i IO14 obsługują kartę microSD. Firmware używa
jako TX linii **IO26**, czyli zegara portu myszy PS/2. Na płytce ta linia
przechodzi przez tranzystorowy konwerter poziomów z podciągnięciem 22 kΩ
do 5 V, więc w gnieździe myszy jest TTL 5 V (wyjście typu otwarty dren).

Są dwie rozsądne opcje:

- **Port myszy jako port szeregowy** (IO26 = TX, IO27 = RX, 5 V TTL):
  przejściówka z wtyku mini-DIN do konwertera USB-UART lub MAX232,
  bez lutowania na płytce i bez szczeliny.
- **Przewody z J2**: RX z IO34 i masa, a TX z lutu na linii IO26 przed
  konwerterem poziomów (3,3 V).

Przed podłączeniem czegokolwiek sprawdź to ze schematem płytki.
