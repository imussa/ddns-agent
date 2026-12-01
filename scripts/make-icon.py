"""生成应用图标源图（1024x1024 PNG）。改动设计后重跑，再执行 pnpm tauri icon。"""

from pathlib import Path

from PIL import Image, ImageDraw, ImageFilter

S = 1024
OUT = Path(__file__).resolve().parent / "icon.png"

BG_TOP = (11, 17, 27)
BG_BOT = (19, 30, 45)
ACCENT_TOP = (56, 189, 248)
ACCENT_BOT = (13, 148, 212)
HOLE = (12, 18, 29)


def vertical_gradient(top: tuple[int, int, int], bottom: tuple[int, int, int]) -> Image.Image:
    strip = Image.new("RGB", (1, S))
    for y in range(S):
        t = y / (S - 1)
        strip.putpixel(
            (0, y),
            tuple(round(top[i] + (bottom[i] - top[i]) * t) for i in range(3)),
        )
    return strip.resize((S, S))


img = Image.new("RGBA", (S, S), (0, 0, 0, 0))

mask = Image.new("L", (S, S), 0)
ImageDraw.Draw(mask).rounded_rectangle([0, 0, S - 1, S - 1], radius=232, fill=255)
img.paste(vertical_gradient(BG_TOP, BG_BOT), (0, 0), mask)

cx, cy, r = 512, 402, 168

# 定位图标底部的投影
shadow = Image.new("RGBA", (S, S), (0, 0, 0, 0))
ImageDraw.Draw(shadow).ellipse([cx - 180, 780, cx + 180, 862], fill=(0, 0, 0, 95))
img.alpha_composite(shadow.filter(ImageFilter.GaussianBlur(30)))

pin_mask = Image.new("L", (S, S), 0)
pd = ImageDraw.Draw(pin_mask)
pd.ellipse([cx - r, cy - r, cx + r, cy + r], fill=255)
pd.polygon([(cx - 146, cy + 92), (cx + 146, cy + 92), (cx, 806)], fill=255)
img.paste(vertical_gradient(ACCENT_TOP, ACCENT_BOT), (0, 0), pin_mask)

hole_r = 64
hd = ImageDraw.Draw(img)
hd.ellipse([cx - hole_r, cy - 22 - hole_r, cx + hole_r, cy - 22 + hole_r], fill=HOLE)

ImageDraw.Draw(img).rounded_rectangle(
    [2, 2, S - 3, S - 3], radius=231, outline=(38, 54, 76, 255), width=4
)

img.save(OUT)
print(f"written {OUT} ({OUT.stat().st_size} bytes)")
