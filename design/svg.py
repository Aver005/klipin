"""Кирпичики картинок для README. GitHub не грузит шрифты, поэтому текст превращаем в контуры."""

from functools import cache
from pathlib import Path

from fontTools.pens.svgPathPen import SVGPathPen
from fontTools.ttLib import TTFont
from fontTools.varLib.instancer import instantiateVariableFont

ROOT = Path(__file__).resolve().parent.parent
FONTS = ROOT / "apps/window/node_modules/@fontsource-variable/geist/files"
OUT = ROOT / "docs/readme"

GROUND, SIDE, RAISED, EDGE = "#121016", "#18151d", "#25222a", "#37333f"
INK, DIM, FAINT = "#f0eef3", "#a29ea9", "#6d6877"
AMBER, ON_AMBER, DONE, TROUBLE, SKY = "#f2a93b", "#241402", "#6fcf86", "#ef6b58", "#8fd3f0"


@cache
def face(subset: str, weight: int) -> TTFont:
    return instantiateVariableFont(TTFont(FONTS / f"geist-{subset}-wght-normal.woff2"), {"wght": weight})


@cache
def glyph(char: str, weight: int) -> tuple[str, float]:
    """Контур и ширина буквы в единицах шрифта."""
    for subset in ("cyrillic", "latin", "latin-ext"):
        font = face(subset, weight)
        name = font.getBestCmap().get(ord(char))
        if name:
            pen = SVGPathPen(font.getGlyphSet(), ntos=lambda n: str(round(n)))
            font.getGlyphSet()[name].draw(pen)
            return pen.getCommands(), font["hmtx"][name][0]
    raise ValueError(f"В Geist нет символа «{char}»")


def width(line: str, size: float, weight: int = 500, tracking: float = 0) -> float:
    return sum(glyph(c, weight)[1] / 1000 + tracking for c in line) * size


def text(line: str, x: float, y: float, size: float, weight: int = 500, fill: str = INK, anchor: str = "start", tracking: float = 0, extra: str = "") -> str:
    """`tracking` — в долях размера, как em в CSS."""
    x -= width(line, size, weight, tracking) * {"start": 0, "middle": 0.5, "end": 1}[anchor]
    k, at, parts = size / 1000, 0.0, []
    for char in line:
        path, step = glyph(char, weight)
        if path:
            parts.append(f'<path transform="translate({at:.0f})" d="{path}"/>')
        at += step + tracking * 1000
    return f'<g {extra}><g fill="{fill}" transform="translate({x:.1f} {y:.1f}) scale({k:.4f} {-k:.4f})">{"".join(parts)}</g></g>'


def rect(x: float, y: float, w: float, h: float, r: float = 0, fill: str = RAISED, extra: str = "") -> str:
    return f'<rect x="{x:.1f}" y="{y:.1f}" width="{w:.1f}" height="{h:.1f}" rx="{r}" fill="{fill}" {extra}/>'


def pin(x: float, y: float, height: float, fill: str = AMBER, hole: str = GROUND) -> str:
    """Знак Клипина: капля остриём в точке (x, y)."""
    return (
        f'<g transform="translate({x:.1f} {y:.1f}) scale({height / 100:.4f})">'
        f'<path fill="{fill}" d="M0 0-29.8-33.4A40 40 0 1 1 29.8-33.4Z"/>'
        f'<path fill="{hole}" d="M-9.500-79.500v39l31-19.500z"/></g>'
    )


def picture(name: str, w: int, h: int, title: str, css: str, defs: str, body: str) -> None:
    """Плашка со скруглением: одинаково сидит на светлой и тёмной теме GitHub."""
    OUT.mkdir(parents=True, exist_ok=True)
    svg = (
        f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {w} {h}" width="{w}" height="{h}" role="img" aria-label="{title}">'
        f"<title>{title}</title><style>{css}"
        "@media (prefers-reduced-motion:reduce){*{animation:none!important}}</style>"
        f'<defs><clipPath id="card"><rect width="{w}" height="{h}" rx="28"/></clipPath>{defs}</defs>'
        f'<g clip-path="url(#card)">{rect(0, 0, w, h, fill=GROUND)}{body}</g>'
        f'<rect x=".5" y=".5" width="{w - 1}" height="{h - 1}" rx="27.5" fill="none" stroke="#fff" stroke-opacity=".09"/></svg>\n'
    )
    path = OUT / f"{name}.svg"
    path.write_text(svg, encoding="utf-8", newline="\n")
    print(f"{path.name}: {len(svg) / 1024:.0f} КБ")
