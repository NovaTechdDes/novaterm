"""Genera el icono de NovaTerm con los colores del tema (src/colors.rs).

Uso:  python3 assets/icon/make_icon.py   (requiere Pillow)

Salida, junto a este script:
  icon.png       256x256, para el README y para Linux (.desktop)
  icon.ico       16..256, se incrusta en novaterm.exe (build.rs)
  icon-64.rgba   64x64 RGBA sin cabecera, icono de la ventana (src/main.rs)
"""

from pathlib import Path

from PIL import Image, ImageDraw

OUT = Path(__file__).resolve().parent
S = 1024  # se dibuja grande y se reduce: bordes suaves

BG = (0x1E, 0x20, 0x30, 255)      # fondo de la terminal
BORDER = (0x36, 0x4A, 0x82, 255)  # color de selección
TEXT = (0xC8, 0xD3, 0xF5, 255)    # texto
ACCENT = (0xD9, 0x77, 0x57, 255)  # naranja Claude


def star(d: ImageDraw.ImageDraw, cx: float, cy: float, r: float, color) -> None:
    """Estrella de 4 puntas (la "nova")."""
    w = r * 0.28
    d.polygon(
        [(cx, cy - r), (cx + w, cy - w), (cx + r, cy), (cx + w, cy + w),
         (cx, cy + r), (cx - w, cy + w), (cx - r, cy), (cx - w, cy - w)],
        fill=color,
    )


def draw() -> Image.Image:
    img = Image.new("RGBA", (S, S), (0, 0, 0, 0))
    d = ImageDraw.Draw(img)

    m = S * 0.04
    d.rounded_rectangle((m, m, S - m, S - m), radius=S * 0.22, fill=BG,
                        outline=BORDER, width=int(S * 0.03))

    # Prompt ">"
    lw = int(S * 0.085)
    x0, x1 = S * 0.22, S * 0.46
    y0, ym, y1 = S * 0.33, S * 0.52, S * 0.71
    d.line([(x0, y0), (x1, ym), (x0, y1)], fill=TEXT, width=lw, joint="curve")
    for x, y in [(x0, y0), (x1, ym), (x0, y1)]:
        d.ellipse((x - lw / 2, y - lw / 2, x + lw / 2, y + lw / 2), fill=TEXT)

    # Cursor
    d.rounded_rectangle((S * 0.53, S * 0.64, S * 0.80, S * 0.73),
                        radius=S * 0.02, fill=ACCENT)

    # Nova
    star(d, S * 0.71, S * 0.33, S * 0.13, ACCENT)
    return img


def main() -> None:
    big = draw()
    big.resize((256, 256), Image.LANCZOS).save(OUT / "icon.png")
    big.save(OUT / "icon.ico",
             sizes=[(16, 16), (24, 24), (32, 32), (48, 48), (64, 64), (128, 128), (256, 256)])
    (OUT / "icon-64.rgba").write_bytes(big.resize((64, 64), Image.LANCZOS).tobytes())


if __name__ == "__main__":
    main()
