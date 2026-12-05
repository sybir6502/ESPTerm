import sys
out = ["// Wygenerowane z kodeków Pythona (scripts: gen_cp.py). Nie edytować ręcznie.",
       "// Tabela: bajty 0x80..=0xFF -> znak Unicode ('\\0' = brak mapowania).", ""]
for name, codec in [("CP437","cp437"),("CP852","cp852"),("ISO_8859_1","latin-1"),("ISO_8859_2","iso8859-2")]:
    out.append(f"pub(crate) static {name}: [char; 128] = [")
    row=[]
    for b in range(0x80,0x100):
        if codec.startswith(("latin","iso")) and b < 0xA0:
            ch = "\\0"
        else:
            ch = bytes([b]).decode(codec)
            ch = "\\u{%04X}" % ord(ch)
        row.append(f"'{ch}'")
    for i in range(0,128,8):
        out.append("    " + ", ".join(row[i:i+8]) + ",")
    out.append("];\n")
print("\n".join(out))
