#!/usr/bin/env python3
# SPDX-License-Identifier: AGPL-3.0-or-later
"""Icônes de kom (zone de notification de la barre des tâches et icône de l'exe), dessinées au pixel.

Signe de la famille « Section » (direction A, docs/logos/final/kom) : le disque bleu, la face de la prise D-sub
découpée en creux (une coupe en trapèze), la face plus claire au milieu, ses neuf broches en creux. Couleurs gardées
telles quelles (les trois jeux du générateur de la famille : normal, fond clair, fond sombre).

Règles Microsoft appliquées (learn.microsoft.com, « Construct your Windows app's icon » et « Notifications and the
Notification Area ») :
- zone de notification = petite icône : 16 px à 100 %, 20 px à 125 %, 24 px à 150 %, 32 px à 200 % ; Windows prend
  l'image de la taille exacte si l'ICO la contient, sinon la suivante au-dessus réduite : d'où 16, 20, 24 et 32 px
  dessinés chacun sur sa grille (traits horizontaux calés sur les pixels, épaisseur de coupe choisie par taille,
  broches seulement là où elles tiennent), pas une réduction du grand logo ;
- au minimum 16, 24, 32, 48 et 256 px dans l'ICO (256 px : Windows ne fait que réduire) ;
- fond transparent ; une variante pour la barre claire, une pour la barre sombre (contraste ≥ 3:1, WCAG 1.4.11,
  vérifié ci-dessous et écrit dans docs/logo/kom-contrastes.txt).

Sorties (dans le dépôt, reproductibles, Python 3 sans module externe) :
  docs/logo/kom.ico              icône de l'exe, ressource 1 (couleurs normales) : 16 20 24 32 48 64 128 256
  docs/logo/kom-barre-clair.ico  zone de notification, barre claire (ressource 2) : 16 20 24 32 48 256
  docs/logo/kom-barre-sombre.ico zone de notification, barre sombre (ressource 3) : 16 20 24 32 48 256
  docs/logo/kom-contrastes.txt   contrastes mesurés

  python3 tools/icone_barre.py                  régénère les fichiers ci-dessus
  python3 tools/icone_barre.py --planche DIR    + planche de contrôle agrandie (DIR/planche.png ; légendes par
                                                ImageMagick `magick` s'il est présent) et chaque image en PNG
                                                (DIR/png/), hors dépôt
"""
import math
import pathlib
import shutil
import struct
import subprocess
import sys
import zlib

ROOT = pathlib.Path(__file__).resolve().parent.parent
LOGO = ROOT / "docs" / "logo"
OLD_ICO = ROOT.parent / "docs" / "logos" / "final" / "kom" / "kom.ico"   # icône 1.7.x (famille), pour la planche

# couleurs du générateur de la famille (docs/logos/final/src/build.py, kom : #0078d4) : (disque A, B), (face A, B)
COLORS = {
    "normal": (("#0080e1", "#006bbc"), ("#008efa", "#0077d1")),
    "clair": (("#005ba1", "#004a82"), ("#0078d4", "#0061ab")),    # barre claire : bleus plus profonds
    "sombre": (("#008bf5", "#0074cc"), ("#59a7e3", "#5597c9")),   # barre sombre : bleus plus lumineux
}
# fonds de la barre des tâches (Windows 11 clair / sombre, Windows 10 sombre) pour le contrôle du contraste
TASKBAR = {"clair": ["#f3f3f3", "#eeeeee"], "sombre": ["#202020", "#1c1c1c", "#101010"]}

# ---------------------------------------------------------------- dessin, une grille par taille
# Coordonnées en pixels de la taille visée. `c` = centre du disque : 7,5 / 9,5 / 11,5 (disque de 15 / 19 / 23 px,
# un pixel central : rangées de broches impaires symétriques) ou 16. Face = trapèze intérieur : haut `it`, bas `ib`
# (bords sur des pixels entiers), demi-largeurs `iht` en haut, `ihb` en bas ; la coupe (largeur `g`) l'entoure.
# Broches : (x, y, l, h) carré de pixels entiers, ou (x, y, rayon) disque.
SMALL = {
    # 100 % : face 9 x 5, pas de broches (une broche d'un pixel et sa marge élargiraient la face jusqu'au bord)
    16: dict(c=7.5, r=7.55, g=1, it=5, ib=10, iht=4.6, ihb=2.9, pins=[]),
    # 125 % : face 11 x 5, neuf broches d'un pixel au pas de 2 (rangées 5 + 4 centrées sur le pixel central)
    20: dict(c=9.5, r=9.55, g=1, it=7, ib=12, iht=5.6, ihb=3.8,
             pins=[(x, 8, 1, 1) for x in (5, 7, 9, 11, 13)] + [(x, 10, 1, 1) for x in (6, 8, 10, 12)]),
    # 150 % : face 13 x 7, mêmes broches, deux rangées de marge en haut et en bas
    24: dict(c=11.5, r=11.55, g=1, it=8, ib=15, iht=6.3, ihb=4.0,
             pins=[(x, 10, 1, 1) for x in (7, 9, 11, 13, 15)] + [(x, 12, 1, 1) for x in (8, 10, 12, 14)]),
    # 200 % : coupe de 2 px, broches 2 x 2 au pas de 3 (proportions du logo : trou = 2/3 du pas) ; la rangée du
    # bas, décalée d'un demi-pas, garde le rythme régulier (calée au pixel, un demi-pixel à gauche de l'axe : un
    # écart central de 2 px pour la centrer se voyait davantage)
    32: dict(c=16, r=15.75, g=2, it=11, ib=21, iht=8.8, ihb=6.0,
             pins=[(x, 13, 2, 2) for x in (9, 12, 15, 18, 21)] + [(x, 17, 2, 2) for x in (10, 13, 16, 19)]),
}


def logo_geom(n):
    """Grandes tailles : le logo exact (grille 96 mise à l'échelle), broches comprises."""
    s = n / 96
    return dict(c=48 * s, r=40 * s, g=5 * s, it=36.5 * s, ib=61.5 * s, iht=22.5 * s, ihb=14.5 * s,
                pins=[(x * s, 44 * s, 2.6 * s) for x in (32.8, 40.4, 48, 55.6, 63.2)]
                     + [(x * s, 53.5 * s, 2.6 * s) for x in (36.6, 44.2, 51.8, 59.4)])


def hexrgb(h):
    return tuple(int(h[i:i + 2], 16) / 255 for i in (1, 3, 5))


def lerp(a, b, t):
    return tuple(x + (y - x) * t for x, y in zip(a, b))


def quad(it, ib, iht, ihb, cx, d):
    """Trapèze isocèle (la face) agrandi de d de tous côtés, côtés obliques compris (d = 0 : la face)."""
    sx = (iht - ihb) / (ib - it)              # pente des côtés obliques (dx par dy)
    k = d * math.sqrt(1 + sx * sx)            # décalage horizontal équivalent d'un côté oblique
    return it - d, ib + d, (lambda y: ihb + (iht - ihb) * (ib - y) / (ib - it) + k), cx


def inside_quad(q, x, y):
    t, b, hw, cx = q
    return t <= y < b and abs(x - cx) <= hw(y)


def render(n, geo, colors, ss):
    """RGBA (liste de n*n tuples 0..255), suréchantillonnage ss x ss par pixel."""
    (da, db), (fa, fb) = [(hexrgb(a), hexrgb(b)) for a, b in colors]
    c = geo["c"]
    inner = quad(geo["it"], geo["ib"], geo["iht"], geo["ihb"], c, 0)
    outer = quad(geo["it"], geo["ib"], geo["iht"], geo["ihb"], c, geo["g"])
    r2 = geo["r"] ** 2
    pins = geo["pins"]
    px = []
    for j in range(n):
        for i in range(n):
            acc = [0.0, 0.0, 0.0, 0.0]
            for sj in range(ss):
                y = j + (sj + .5) / ss
                for si in range(ss):
                    x = i + (si + .5) / ss
                    if (x - c) ** 2 + (y - c) ** 2 > r2:
                        continue
                    if inside_quad(outer, x, y) and not inside_quad(inner, x, y):
                        continue                                  # la coupe : transparente
                    t = (x + y) / (2 * n)                   # dégradé à 45°, haut-gauche -> bas-droite
                    if inside_quad(inner, x, y):
                        hole = False
                        for p in pins:
                            if len(p) == 4:
                                if p[0] <= x < p[0] + p[2] and p[1] <= y < p[1] + p[3]:
                                    hole = True
                            elif (x - p[0]) ** 2 + (y - p[1]) ** 2 <= p[2] ** 2:
                                hole = True
                        if hole:
                            continue                              # broche : transparente
                        col = lerp(fa, fb, t)
                    else:
                        col = lerp(da, db, t)
                    acc[0] += col[0]; acc[1] += col[1]; acc[2] += col[2]; acc[3] += 1
            a = acc[3] / (ss * ss)
            if acc[3]:
                px.append(tuple(round(v / acc[3] * 255) for v in acc[:3]) + (round(a * 255),))
            else:
                px.append((0, 0, 0, 0))
    return px


def geometry(n):
    return SMALL[n] if n in SMALL else logo_geom(n)


# ---------------------------------------------------------------- fichiers PNG / ICO
def png_bytes(n, px, w=None):
    w = w or n
    h = len(px) // w
    raw = b"".join(b"\0" + bytes(v for p in px[y * w:(y + 1) * w] for v in p) for y in range(h))
    chunk = lambda t, d: struct.pack(">I", len(d)) + t + d + struct.pack(">I", zlib.crc32(t + d) & 0xffffffff)
    return (b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", struct.pack(">IIBBBBB", w, h, 8, 6, 0, 0, 0))
            + chunk(b"IDAT", zlib.compress(raw, 9)) + chunk(b"IEND", b""))


def dib_bytes(n, px):
    """Image d'ICO en BMP 32 bits (BGRA, de bas en haut) + masque ET : lue par toutes les versions de Windows."""
    hdr = struct.pack("<IiiHHIIiiII", 40, n, n * 2, 1, 32, 0, 0, 0, 0, 0, 0)
    rows = b"".join(bytes(v for (r, g, b, a) in px[y * n:(y + 1) * n] for v in (b, g, r, a)) for y in reversed(range(n)))
    stride = ((n + 31) // 32) * 4
    mask = bytearray()
    for y in reversed(range(n)):
        row = bytearray(stride)
        for x in range(n):
            if px[y * n + x][3] == 0:
                row[x // 8] |= 0x80 >> (x % 8)
        mask += row
    return hdr + rows + bytes(mask)


def ico_bytes(images):
    """images : [(n, px)] ; 256 px en PNG, les autres en BMP."""
    data = [png_bytes(n, px) if n >= 256 else dib_bytes(n, px) for n, px in images]
    out = struct.pack("<HHH", 0, 1, len(images))
    off = 6 + 16 * len(images)
    for (n, _), d in zip(images, data):
        out += struct.pack("<BBBBHHII", n % 256, n % 256, 0, 0, 1, 32, len(d), off)
        off += len(d)
    return out + b"".join(data)


def read_ico(path):
    """{taille: px} des images BMP 32 bits d'un ICO (pour la planche : l'ancienne icône)."""
    b = path.read_bytes()
    count = struct.unpack_from("<H", b, 4)[0]
    res = {}
    for k in range(count):
        w, h, _, _, _, bpp, size, off = struct.unpack_from("<BBBBHHII", b, 6 + 16 * k)
        n = w or 256
        d = b[off:off + size]
        if d[:4] == b"\x89PNG" or struct.unpack_from("<H", d, 14)[0] != 32:
            continue
        rows = [d[40 + y * n * 4:40 + (y + 1) * n * 4] for y in range(n)][::-1]
        res[n] = [(row[x * 4 + 2], row[x * 4 + 1], row[x * 4], row[x * 4 + 3]) for row in rows for x in range(n)]
    return res


def downscale(px, n, m):
    """Réduction n -> m (moyenne pondérée par l'alpha, boîte) : ce que fait Windows faute d'image à la bonne taille."""
    out = []
    f = n / m
    for j in range(m):
        for i in range(m):
            acc = [0.0] * 4
            wsum = 0.0
            y0, y1, x0, x1 = j * f, (j + 1) * f, i * f, (i + 1) * f
            for y in range(int(y0), min(n, math.ceil(y1))):
                wy = min(y1, y + 1) - max(y0, y)
                for x in range(int(x0), min(n, math.ceil(x1))):
                    wgt = wy * (min(x1, x + 1) - max(x0, x))
                    r, g, b, a = px[y * n + x]
                    acc[0] += r * a * wgt; acc[1] += g * a * wgt; acc[2] += b * a * wgt; acc[3] += a * wgt
                    wsum += wgt
            a = acc[3] / wsum
            out.append((round(acc[0] / acc[3]) if acc[3] else 0, round(acc[1] / acc[3]) if acc[3] else 0,
                        round(acc[2] / acc[3]) if acc[3] else 0, round(a)))
    return out


# ---------------------------------------------------------------- contraste
def lum(rgb):
    f = lambda c: c / 12.92 if c <= .04045 else ((c + .055) / 1.055) ** 2.4
    r, g, b = (f(v) for v in rgb)
    return .2126 * r + .7152 * g + .0722 * b


def ratio(a, b):
    la, lb = sorted((lum(a), lum(b)), reverse=True)
    return (la + .05) / (lb + .05)


def contrast_report():
    lines = ["Contraste du disque (couleur la moins contrastée du dégradé) sur la barre des tâches ; minimum 3:1",
             "(WCAG 2.x 1.4.11, élément graphique). Coupe et broches transparentes : elles prennent la couleur de la",
             "barre et contrastent avec le disque du même rapport.", ""]
    ok = True
    for var, bgs in (("clair", TASKBAR["clair"]), ("sombre", TASKBAR["sombre"]), ("normal", TASKBAR["clair"] + TASKBAR["sombre"])):
        (da, db), (fa, fb) = COLORS[var]
        for bg in bgs:
            r_disc = min(ratio(hexrgb(da), hexrgb(bg)), ratio(hexrgb(db), hexrgb(bg)))
            r_face = min(ratio(hexrgb(fa), hexrgb(bg)), ratio(hexrgb(fb), hexrgb(bg)))
            need = var != "normal"
            if need and r_disc < 3:
                ok = False
            lines.append(f"{var:7s} sur {bg} : disque {r_disc:4.2f}:1, face {r_face:4.2f}:1"
                         + ("" if need else "   (icône de l'exe, pas de la barre : pour information)"))
    return "\n".join(lines) + "\n", ok


# ---------------------------------------------------------------- planche de contrôle
def planche(out_dir, icons):
    """Grille agrandie x8 (pixels nets) : ancienne / nouvelle à 16, 20, 24, 32 px, sur barre claire et sombre,
    puis une ligne à taille réelle ; légendes ajoutées par ImageMagick s'il est là."""
    old = read_ico(OLD_ICO) if OLD_ICO.is_file() else {}
    old_at = {}
    for n in (16, 20, 24, 32):
        if n in old:
            old_at[n] = old[n]
        elif old:
            m = min(k for k in old if k > n)                      # comme Windows : la taille au-dessus, réduite
            old_at[n] = downscale(old[m], m, n)
    Z, PAD, LAB = 8, 24, 40
    NOM = {"clair": "claire", "sombre": "sombre"}
    sizes = (16, 20, 24, 32)
    cell = 32 * Z + PAD
    rows = [("clair", "ancienne"), ("clair", "nouvelle"), ("sombre", "ancienne"), ("sombre", "nouvelle")]
    W = LAB * 4 + PAD + cell * len(sizes)
    H_big = PAD + LAB + len(rows) * (cell + LAB)
    H = H_big + 2 * (64 + LAB) + PAD
    canvas = [(255, 255, 255)] * (W * H)

    def fill(x0, y0, w, h, col):
        for y in range(y0, y0 + h):
            canvas[y * W + x0:y * W + x0 + w] = [col] * w

    def blit(px, n, x0, y0, z, bg):
        for j in range(n):
            for i in range(n):
                r, g, b, a = px[j * n + i]
                c = tuple(round(v * a / 255 + w * (255 - a) / 255) for v, w in zip((r, g, b), bg))
                for y in range(y0 + j * z, y0 + (j + 1) * z):
                    canvas[y * W + x0 + i * z:y * W + x0 + (i + 1) * z] = [c] * z

    labels = []
    for ri, (theme, which) in enumerate(rows):
        bg = tuple(round(v * 255) for v in hexrgb(TASKBAR[theme][0]))
        y0 = PAD + LAB + ri * (cell + LAB) + LAB
        fill(0, y0 - LAB, W, cell + LAB, bg)
        labels.append((PAD, y0 - LAB + 26, theme, f"barre {NOM[theme]} : {which} icône" + (" (1.7.x)" if which == "ancienne" else "")))
        for si, n in enumerate(sizes):
            x0 = LAB * 4 + PAD + si * cell
            px = icons[theme][n] if which == "nouvelle" else old_at.get(n)
            if px:
                blit(px, n, x0 + (32 - n) * Z // 2, y0 + (32 - n) * Z // 2, Z, bg)
            if ri == 0:
                labels.append((x0, PAD + 20, "clair", f"{n} px ({ {16: 100, 20: 125, 24: 150, 32: 200}[n] } %%)"))
    # taille réelle : la nouvelle icône sur une bande de barre des tâches (48 px), puis l'ancienne
    for k, theme in enumerate(("clair", "sombre")):
        bg = tuple(round(v * 255) for v in hexrgb(TASKBAR[theme][0]))
        y0 = H_big + k * (64 + LAB)
        fill(0, y0, W, 64 + LAB, bg)
        labels.append((PAD, y0 + 26, theme, f"taille réelle, barre {NOM[theme]} - nouvelle 16 20 24 32 | ancienne 16 20 24 32"))
        x = PAD
        for which in ("nouvelle", "ancienne"):
            for n in sizes:
                px = icons[theme][n] if which == "nouvelle" else old_at.get(n)
                if px:
                    blit(px, n, x, y0 + LAB + (48 - n) // 2, 1, bg)
                x += 48
            x += 48
    out_dir.mkdir(parents=True, exist_ok=True)
    flat = [p + (255,) for p in canvas]
    path = out_dir / "planche.png"
    path.write_bytes(png_bytes(W, flat, W))
    if shutil.which("magick"):
        font = subprocess.run(["fc-match", "-f", "%{file}", "sans"], capture_output=True, text=True).stdout.strip() \
            if shutil.which("fc-match") else ""
        args = ["magick", str(path)] + (["-font", font] if font else []) + ["-pointsize", "16"]
        for (x, y, theme, text) in labels:
            args += ["-fill", "#13202a" if theme == "clair" else "#eef3f6", "-annotate", f"+{x}+{y}", text]
        subprocess.run(args + [str(path)], check=True)
    return path


# ---------------------------------------------------------------- main
def main(argv):
    pl = pathlib.Path(argv[argv.index("--planche") + 1]).expanduser() if "--planche" in argv else None
    if pl:
        (pl / "png").mkdir(parents=True, exist_ok=True)
    icons = {}
    for var in ("normal", "clair", "sombre"):
        icons[var] = {}
        sizes = (16, 20, 24, 32, 48, 64, 128, 256) if var == "normal" else (16, 20, 24, 32, 48, 256)
        for n in sizes:
            ss = 16 if n <= 48 else (6 if n <= 128 else 3)
            icons[var][n] = render(n, geometry(n), COLORS[var], ss)
            if pl:
                (pl / "png" / f"kom-{var}-{n}.png").write_bytes(png_bytes(n, icons[var][n]))
        name = "kom.ico" if var == "normal" else f"kom-barre-{var}.ico"
        (LOGO / name).write_bytes(ico_bytes([(n, icons[var][n]) for n in sizes]))
        print(f"{LOGO / name} : {', '.join(map(str, sizes))} px")
    rep, ok = contrast_report()
    (LOGO / "kom-contrastes.txt").write_text(rep)
    print(rep, end="")
    if pl:
        p = planche(pl, icons)
        print(f"planche : {p}")
    if not ok:
        sys.exit("contraste < 3:1 sur une barre des tâches")


if __name__ == "__main__":
    main(sys.argv[1:])
