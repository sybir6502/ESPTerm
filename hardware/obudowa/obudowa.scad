// ESPTerm – obudowa dla LILYGO TTGO VGA32 v1.4 (FabGL VGA32)
//
// Dwie części: spód (base) i pokrywa (lid), łączone na zakładkę z zatrzaskami.
// Płytka leży złączami VGA i PS/2 w dół (są od spodu płytki).
//
// Układ współrzędnych (mm): X wzdłuż płytki od krawędzi z VGA (0) do krawędzi
// z PS/2 (61), Y w poprzek od krawędzi z czytnikiem microSD (0) do krawędzi
// z micro-USB (32), Z = 0 na spodzie płytki.
//
// Położenia elementów odczytano ze zdjęcia producenta (±0,5 mm). Przed
// drukiem zmierz suwmiarką swój egzemplarz i popraw parametry oznaczone ZMIERZ.
//
// Generowanie STL:
//   openscad -D 'part="base"' -o spod.stl obudowa.scad
//   openscad -D 'part="lid"'  -o pokrywa.stl obudowa.scad
//   openscad -D 'part="print"' -o obie-czesci.stl obudowa.scad

part = "assembly"; // "base", "lid", "assembly" (podgląd złożenia), "print" (obie części do druku)

/* [Płytka] */
pcb_l = 61.0;           // długość płytki bez VGA
pcb_w = 32.1;           // szerokość
pcb_t = 1.6;            // grubość
under_h = 13.0;         // ZMIERZ: wysokość złączy VGA/PS/2 pod płytką
top_h = 7.0;            // wolne miejsce nad płytką (przewody portu szeregowego)

/* [Ścianki] */
wall = 2.4;             // ścianki boczne
floor_t = 2.0;          // dno
top_t = 2.0;            // sufit pokrywy
clr = 0.4;              // luz wokół płytki
lip_h = 3.0;            // wysokość zakładki spód/pokrywa
lip_t = 1.0;            // grubość zakładki (część spodu)
fit = 0.2;              // luz w zakładce
corner_r = 2.0;         // promień zaokrąglenia narożników
snap = true;            // zatrzaski w zakładce
snap_h = 0.4;           // wysokość zatrzasku

/* [VGA] */
vga_flange_x = -0.8;    // ZMIERZ: przód kołnierza VGA względem krawędzi płytki
vga_y = 16.05;          // środek złącza
vga_z = -6.3;           // ZMIERZ: środek złącza (kołnierz 12,5 mm pod płytką)
vga_shell = [19.0, 10.5]; // otwór na kołnierz „D” (szer. x wys.)
vga_post_pitch = 25.0;  // rozstaw słupków (standard DE-15)
vga_post_d = 6.6;       // otwory na słupki sześciokątne (bez ich wykręcania)

/* [PS/2 – jeden wspólny otwór] */
ps2_y = [8.4, 24.0];    // środki gniazd klawiatury i myszy
ps2_z = -6.5;           // ZMIERZ: środek gniazd
ps2_plug_d = 13.0;      // średnica wtyku PS/2 z obudową

/* [Gniazda boczne] */
jack_x = 21.0;          // gniazdo słuchawkowe (krawędź Y=32, pod płytką)
jack_z = -2.6;          // ZMIERZ
jack_cut = [8.0, 6.5];
usb_x = 43.8;           // micro-USB (krawędź Y=32, nad płytką)
usb_z = pcb_t + 1.5;
usb_cut = [11.0, 7.5];
sd_x = 39.4;            // microSD (krawędź Y=0, nad płytką)
sd_z = pcb_t + 0.9;
sd_cut = [14.0, 3.4];

/* [Przewody portu szeregowego] */
serial_wires = false;    // szczelina na przewody z J2 (niepotrzebna, gdy port szeregowy jest w gnieździe myszy)
wire_x = 33.6;          // przy złączu J2 (IO34, IO39, GND, 3V3, IO2, IO12–14)
wire_slot = [6.0, 4.0]; // szerokość x wysokość szczeliny (nad płytką, krawędź Y=32)
tie_anchor = true;      // uchwyt na opaskę zaciskową odciążający przewody

/* [Przyciski i podparcie] */
buttons = [[51.4, 1.6], [50.9, 30.2]];  // RST, IO36: otwory w pokrywie
button_d = 3.0;
press_pins = [[12, 1.2], [12, 30.9], [56, 16]]; // kołki dociskające płytkę z góry
ledges_y0 = [[12, 45]];              // podpórki pod krawędzią Y=0 (zakresy X)
ledges_y1 = [[12, 16], [27, 45]];    // pod krawędzią Y=32 (bez gniazda słuchawkowego)
label = "ESPTerm";      // napis na pokrywie ("" = bez napisu)
feet = true;            // wgłębienia na nóżki gumowe 8 mm

$fn = 48;
eps = 0.01;

// --- obrys wnętrza i zewnętrza ---
cx0 = vga_flange_x;
cx1 = pcb_l + clr;
cy0 = -clr;
cy1 = pcb_w + clr;
cz0 = -under_h - 0.2;           // górna powierzchnia dna
split = pcb_t;                  // podział spód/pokrywa
cz1 = pcb_t + top_h;            // sufit wnętrza
ox0 = cx0 - wall; ox1 = cx1 + wall;
oy0 = cy0 - wall; oy1 = cy1 + wall;
oz0 = cz0 - floor_t; oz1 = cz1 + top_t;

module rbox(x0, y0, x1, y1, z0, z1, r) {
    hull() for (x = [x0 + r, x1 - r], y = [y0 + r, y1 - r])
        translate([x, y, z0]) cylinder(r = r, h = z1 - z0);
}

module rrect_yz(w, h, r) {  // zaokrąglony prostokąt w płaszczyźnie YZ, oś X
    hull() for (y = [-w/2 + r, w/2 - r], z = [-h/2 + r, h/2 - r])
        translate([0, y, z]) rotate([0, 90, 0]) cylinder(r = r, h = 1, center = true);
}

module rrect_xz(w, h, r) {  // w płaszczyźnie XZ, oś Y
    hull() for (x = [-w/2 + r, w/2 - r], z = [-h/2 + r, h/2 - r])
        translate([x, 0, z]) rotate([90, 0, 0]) cylinder(r = r, h = 1, center = true);
}

// Wszystkie otwory, odejmowane od obu części.
module cutouts() {
    // VGA: kołnierz „D” i słupki
    translate([cx0 - wall/2, vga_y, vga_z]) scale([wall * 3, 1, 1]) rrect_yz(vga_shell[0], vga_shell[1], 2);
    for (s = [-1, 1])
        translate([cx0 - wall * 1.5, vga_y + s * vga_post_pitch / 2, vga_z])
            rotate([0, 90, 0]) cylinder(d = vga_post_d, h = wall * 3);

    // PS/2: jeden otwór na oba wtyki
    translate([cx1 + wall/2, 0, 0]) scale([wall * 3, 1, 1])
        hull() for (y = ps2_y) translate([0, y, ps2_z]) rotate([0, 90, 0]) cylinder(d = ps2_plug_d, h = 1, center = true);

    // gniazdo słuchawkowe
    translate([jack_x, cy1 + wall/2, jack_z]) scale([1, wall * 3, 1]) rrect_xz(jack_cut[0], jack_cut[1], 2);
    // micro-USB
    translate([usb_x, cy1 + wall/2, usb_z]) scale([1, wall * 3, 1]) rrect_xz(usb_cut[0], usb_cut[1], 1.5);
    // microSD i wgłębienie na palec
    translate([sd_x, cy0 - wall/2, sd_z]) scale([1, wall * 3, 1]) rrect_xz(sd_cut[0], sd_cut[1], 0.8);
    translate([sd_x, oy0 - 5.0, sd_z]) rotate([-90, 0, 0]) cylinder(r = 6.0, h = 6.0);

    // szczelina na przewody portu szeregowego (od płaszczyzny płytki w górę)
    if (serial_wires) translate([wire_x - wire_slot[0]/2, cy1 - eps, split - eps])
        cube([wire_slot[0], wall + 2 * eps, wire_slot[1]]);
}

module snaps(grow = 0) {
    if (snap)
        for (x = [cx0 + 15, cx1 - 15], y = [cy0 - lip_t, cy1 + lip_t])
            translate([x, y, split + lip_h / 2])
                scale([3, 1, 1]) sphere(r = snap_h + grow, $fn = 24);
}

module base() {
    difference() {
        union() {
            difference() {
                rbox(ox0, oy0, ox1, oy1, oz0, split, corner_r);
                translate([cx0, cy0, cz0]) cube([cx1 - cx0, cy1 - cy0, split - cz0 + eps]);
            }
            // zakładka: wewnętrzna część ścianki wystaje ponad podział
            difference() {
                rbox(cx0 - lip_t, cy0 - lip_t, cx1 + lip_t, cy1 + lip_t, split - eps, split + lip_h, 0.5);
                translate([cx0, cy0, split - 1]) cube([cx1 - cx0, cy1 - cy0, lip_h + 2]);
            }
            snaps();
            // podpórki pod krawędziami płytki
            for (r = ledges_y0) translate([r[0], cy0 - eps, cz0 - eps]) cube([r[1] - r[0], clr + 0.8, -cz0 + eps]);
            for (r = ledges_y1) translate([r[0], cy1 - clr - 0.8 + eps, cz0 - eps]) cube([r[1] - r[0], clr + 0.8, -cz0 + eps]);
        }
        cutouts();
        if (feet)
            for (x = [ox0 + 7, ox1 - 7], y = [oy0 + 7, oy1 - 7])
                translate([x, y, oz0 - eps]) cylinder(d = 8.4, h = 0.8);
    }
}

module lid() {
    difference() {
        union() {
            difference() {
                rbox(ox0, oy0, ox1, oy1, split, oz1, corner_r);
                translate([cx0, cy0, split - eps]) cube([cx1 - cx0, cy1 - cy0, cz1 - split + eps]);
                // miejsce na zakładkę spodu
                rbox(cx0 - lip_t - fit, cy0 - lip_t - fit, cx1 + lip_t + fit, cy1 + lip_t + fit,
                     split - eps, split + lip_h + fit, 0.5);
            }
            // kołki dociskające płytkę
            for (p = press_pins) translate([p[0], p[1], split + 0.1]) cylinder(d = 2.4, h = cz1 - split);
            // uchwyt na opaskę zaciskową przy szczelinie
            if (serial_wires && tie_anchor)
                difference() {
                    translate([wire_x - 4, cy1 - 7.5, cz1 - 3.2]) cube([8, 4, 3.2 + eps]);
                    translate([wire_x - 5, cy1 - 6.3, cz1 - 2.4]) cube([10, 1.6, 1.4]);
                }
        }
        cutouts();
        snaps(grow = 0.15);
        for (b = buttons) translate([b[0], b[1], cz1 - 1]) cylinder(d = button_d, h = top_t + 2);
        if (label != "")
            translate([(ox0 + ox1) / 2, (oy0 + oy1) / 2, oz1 - 0.6])
                linear_extrude(1) text(label, size = 7, halign = "center", valign = "center",
                                       font = "Liberation Sans:style=Bold");
    }
}

// Uproszczona płytka do podglądu złożenia.
module pcb_preview() {
    color("darkgreen") cube([pcb_l, pcb_w, pcb_t]);
    color("silver") translate([cx0 - 5, vga_y - 8.5, vga_z - 4]) cube([5, 17, 8]);
    color("silver") translate([cx0, vga_y - 15.4, -12.5]) cube([1, 30.8, 12.5]);
    color("purple") for (y = ps2_y) translate([pcb_l - 13, y - 6.8, -13]) cube([13, 13.6, 13]);
    color("dimgray") translate([jack_x - 3, pcb_w - 11, -5]) cube([6, 12, 5]);
    color("silver") translate([usb_x - 4, pcb_w - 5, pcb_t]) cube([8, 6, 2.8]);
    color("silver") translate([sd_x - 6, 0, pcb_t]) cube([12, 13, 1.8]);
}

if (part == "base") translate([0, 0, -oz0]) base();  // dno na stole
else if (part == "lid") lid_print();
else if (part == "print") {
    translate([0, 0, -oz0]) base();
    translate([0, oy1 - oy0 + 6, 0]) lid_print();
}
else {
    color("lightgray", 0.9) base();
    pcb_preview();
    color("steelblue", 0.5) translate([0, 0, 12]) lid();
}

// Pokrywa odwrócona do druku (sufit na stole).
module lid_print() {
    translate([0, oy0 + oy1, oz1]) rotate([180, 0, 0]) lid();
}
