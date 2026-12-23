"""Рисует значки: капля-метка с «играть» внутри. Запуск: python design/icons.py"""

from math import asin, cos, degrees, sin, pi
from pathlib import Path

from PIL import Image, ImageDraw, ImageFont

ROOT = Path(__file__).resolve().parent.parent
TRAY = ROOT / "crates/recorder/icons"
APP = ROOT / "apps/window/src-tauri/icons"
AMBER, INK, GREY, RED = "#f2a93b", "#1d1a22", "#8d8996", "#ef5b4c"
SCALE = 8


def pin(size: int, color: str, sign: str, margin: float, hole: str) -> Image.Image:
    """Капля во всю высоту. `sign`: play, pause или alert."""
    side = size * SCALE
    image = Image.new("RGBA", (side, side))
    draw = ImageDraw.Draw(image)
    top, bottom = side * margin, side * (1 - margin)
    radius = (bottom - top) * 0.40
    x, y = side / 2, top + radius
    draw.ellipse((x - radius, y - radius, x + radius, y + radius), fill=color)
    # Касательные от острия к кругу, чтобы бока капли были ровными.
    reach = bottom - y
    angle = asin(radius / reach)
    touch = [(x + s * radius * cos(angle), y + radius * sin(angle)) for s in (-1, 1)]
    draw.polygon([touch[0], (x, bottom), touch[1]], fill=color)
    r = radius * 0.52
    if sign == "play":
        corners = [(x + r * 1.05 * cos(a) + r * 0.08, y + r * 1.05 * sin(a)) for a in (0, 2 * pi / 3, 4 * pi / 3)]
        draw.polygon(corners, fill=hole)
    elif sign == "pause":
        for s in (-1, 1):
            c = x + s * r * 0.48
            draw.rectangle((c - r * 0.26, y - r * 0.85, c + r * 0.26, y + r * 0.85), fill=hole)
    else:
        w = r * 0.28
        draw.rectangle((x - w, y - r, x + w, y + r * 0.35), fill=hole)
        draw.ellipse((x - w * 1.1, y + r * 0.6, x + w * 1.1, y + r * 0.6 + w * 2.2), fill=hole)
    return image.resize((size, size), Image.LANCZOS)


def app(size: int) -> Image.Image:
    side = size * SCALE
    plate = Image.new("RGBA", (side, side))
    ImageDraw.Draw(plate).rounded_rectangle((0, 0, side - 1, side - 1), side * 0.22, fill=INK)
    plate = plate.resize((size, size), Image.LANCZOS)
    plate.alpha_composite(pin(size, AMBER, "play", 0.15, INK))
    return plate


for name, color, sign in [("tray", AMBER, "play"), ("tray-paused", GREY, "pause"), ("tray-trouble", RED, "alert")]:
    TRAY.mkdir(parents=True, exist_ok=True)
    pin(64, color, sign, 0.02, INK).save(TRAY / f"{name}.png")
APP.mkdir(parents=True, exist_ok=True)
for name, size in [("32x32", 32), ("128x128", 128), ("128x128@2x", 256)]:
    app(size).save(APP / f"{name}.png")
app(256).save(APP / "icon.ico", sizes=[(s, s) for s in (16, 24, 32, 48, 64, 128, 256)])


def banner(width: int, height: int, ground: str, draw_on) -> Image.Image:
    """Картинка установщика: NSIS понимает только BMP без прозрачности."""
    image = Image.new("RGBA", (width, height), ground)
    draw_on(image, ImageDraw.Draw(image))
    return image.convert("RGB")


def side(image: Image.Image, draw: ImageDraw.ImageDraw) -> None:
    w, h = image.size
    big = pin(int(w * 0.62), AMBER, "play", 0.02, INK)
    image.alpha_composite(big, ((w - big.width) // 2, int(h * 0.24)))
    title = ImageFont.truetype("seguisb.ttf", int(w * 0.13))
    draw.text((w / 2, h * 0.63), "Клипин", font=title, fill="#f1eef6", anchor="mm")
    small = ImageFont.truetype("segoeui.ttf", int(w * 0.058))
    draw.multiline_text((w / 2, h * 0.715), "Помнит последние минуты.\nКнопка делает из них клип.", font=small, fill="#aca6b8", anchor="mm", align="center", spacing=int(w * 0.02))


def head(image: Image.Image, draw: ImageDraw.ImageDraw) -> None:
    w, h = image.size
    small = pin(int(h * 0.74), AMBER, "play", 0.02, INK)
    image.alpha_composite(small, (int(h * 0.12), (h - small.height) // 2))


INSTALLER = ROOT / "apps/window/src-tauri/installer"
INSTALLER.mkdir(parents=True, exist_ok=True)
# Вдвое больше нужного: на экранах с масштабом картинка останется чёткой.
banner(328, 628, INK, side).save(INSTALLER / "side.bmp")
banner(300, 114, "#ffffff", head).save(INSTALLER / "head.bmp")
