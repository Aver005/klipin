"""Рисует живые картинки для README. Запуск после `bun install`: python design/readme.py"""

from math import exp, sin
from random import Random

from svg import AMBER, DIM, DONE, EDGE, FAINT, GROUND, INK, ON_AMBER, RAISED, SIDE, SKY, TROUBLE, picture, pin, rect, text, width

W = 1280
EASE = "cubic-bezier(.2,.8,.3,1)"


def frames(name: str, loop: float, steps: list[tuple[float, str]]) -> str:
    """Ключевые кадры в секундах, а не в процентах: так виден сценарий."""
    return f"@keyframes {name}{{" + "".join(f"{at / loop * 100:.2f}%{{{css}}}" for at, css in steps) + "}"


def wave(count: int, seed: int, peaks: dict[int, float], calm: float = 0.2) -> list[float]:
    """Громкость по столбикам, 0–1. Пики затухают вправо медленнее, как настоящий звук."""
    rng, bars = Random(seed), []
    for i in range(count):
        level = calm * (0.55 + 0.45 * sin(i / 7 + seed)) * rng.uniform(0.35, 1.3)
        for at, power in peaks.items():
            level += power * exp(-abs(i - at) / (4.5 if i > at else 1.6)) * rng.uniform(0.75, 1)
        bars.append(min(1, max(0.05, level)))
    return bars


def hero() -> None:
    """Память течёт влево, метки падают, клавиша выхватывает клип."""
    loop, speed, pitch = 12.0, 36, 7
    left, now, middle, half = 64, 1216, 534, 62
    press, extend, notice = 6.6, 7.15, 8.0
    shift = speed * loop
    count = int((now - left + shift) / pitch)
    marks = {1.0: "крик", 2.9: "убийство", 5.0: "взрыв"}
    column = lambda x: int((x - left) / pitch)
    peaks = {column(now + speed * at): 0.85 for at in marks}
    peaks |= {column(now - ago): power for ago, power in ((930, 0.5), (690, 0.7), (520, 0.35), (260, 0.45))}

    at_press = now + speed * press
    usual, stretched = at_press - 159, now + speed * min(marks) - 42
    css = [
        frames("flow", loop, [(0, "transform:none"), (loop, f"transform:translateX(-{shift}px)")]),
        frames("tape", loop, [(0, "opacity:0"), (0.5, "opacity:1"), (loop - 0.6, "opacity:1"), (loop, "opacity:0")]),
        frames("key", loop, [(0, "transform:none"), (press - 0.1, "transform:none"), (press, "transform:translateY(9px)"), (press + 0.22, "transform:none"), (loop, "transform:none")]),
        frames("glow", loop, [(0, "opacity:0"), (press - 0.05, "opacity:0"), (press + 0.05, "opacity:1"), (press + 1.3, "opacity:0"), (loop, "opacity:0")]),
        frames("said", loop, [(0, "opacity:0;transform:translateX(24px)"), (notice, f"opacity:0;transform:translateX(24px);animation-timing-function:{EASE}"), (notice + 0.4, "opacity:1;transform:none"), (loop - 0.7, "opacity:1;transform:none"), (loop - 0.3, "opacity:0;transform:none"), (loop, "opacity:0;transform:none")]),
        frames("frame", loop, [(0, "opacity:0"), (press, "opacity:0"), (press + 0.15, "opacity:1"), (loop, "opacity:1")]),
        frames("grow", loop, [(0, f"transform:translateX({usual - stretched:.0f}px)"), (extend, f"transform:translateX({usual - stretched:.0f}px);animation-timing-function:{EASE}"), (extend + 0.5, "transform:none"), (loop, "transform:none")]),
        "@keyframes beat{50%{opacity:.25}}",
        f".flow{{animation:flow {loop}s linear infinite}}.tape{{animation:tape {loop}s linear infinite}}",
        f".key{{animation:key {loop}s infinite}}.glow{{animation:glow {loop}s infinite}}.said{{animation:said {loop}s infinite}}",
        f".frame{{animation:frame {loop}s infinite}}.grow{{animation:grow {loop}s infinite}}.beat{{animation:beat 1.6s ease-in-out infinite}}",
    ]

    bars, hot_steps = [], {}
    for i, level in enumerate(wave(count, 5, peaks)):
        x, h = left + i * pitch, level * half
        hot = stretched <= x <= at_press
        style = ""
        if hot:
            # Клип набирается справа налево: сперва обычная длина, потом то, что добавила цепочка.
            at = press + (at_press - x) / 159 * 0.35 if x > usual else extend + (usual - x) / (usual - stretched) * 0.4
            step = round(at, 1)
            hot_steps[step] = f"h{round(step * 10)}"
            style = f'class="{hot_steps[step]}"'
        bars.append(rect(x, middle - h, 4, h * 2, 2, AMBER if hot else "#57515f", style))
    for at, name in hot_steps.items():
        css.append(frames(name, loop, [(0, "fill:#57515f"), (at, "fill:#57515f"), (at + 0.12, f"fill:{AMBER}"), (loop, f"fill:{AMBER}")]) + f".{name}{{animation:{name} {loop}s linear infinite}}")

    drops = []
    for n, (at, label) in enumerate(marks.items()):
        x = now + speed * at
        css.append(frames(f"m{n}", loop, [(0, "opacity:0;transform:translateY(-46px)"), (at + 0.15, "opacity:0;transform:translateY(-46px);animation-timing-function:cubic-bezier(.3,1.7,.5,1)"), (at + 0.55, "opacity:1;transform:none"), (loop, "opacity:1;transform:none")]) + f".m{n}{{animation:m{n} {loop}s infinite}}")
        drops.append(f'<g class="m{n}">{pin(x, middle - half - 8, 34)}{text(label, x, middle - half - 50, 16, 500, DIM, "middle")}</g>')

    box_y, box_h = middle - half - 2, half * 2 + 4
    clip = (
        f'<g class="frame"><clipPath id="cut">{rect(stretched - 4, box_y - 4, at_press - stretched + 4, box_h + 8)}</clipPath>'
        f'<g clip-path="url(#cut)"><g class="grow">{rect(stretched, box_y, at_press - stretched + 400, box_h, 12, AMBER, "fill-opacity=\".13\"")}'
        f'<path d="M{stretched + 14:.1f} {box_y}h-2a12 12 0 0 0-12 12v{box_h - 24}a12 12 0 0 0 12 12h2" fill="none" stroke="{AMBER}" stroke-width="3"/></g></g>'
        f'<path d="M{at_press - 14:.1f} {box_y}h2a12 12 0 0 1 12 12v{box_h - 24}a12 12 0 0 1-12 12h-2" fill="none" stroke="{AMBER}" stroke-width="3"/></g>'
    )

    def key(x: float, digit: str, label: str, live: bool) -> str:
        top, foot, ink = (AMBER, "#a86c17", ON_AMBER) if live else (RAISED, "#17141b", INK)
        cap = rect(x, 92, 116, 116, 22, top) + rect(x + 9, 97, 98, 100, 17, "#fff", 'fill-opacity=".09"') + text(digit, x + 26, 142, 40, 600, ink) + text(label, x + 26, 182, 17, 600, ink)
        return rect(x, 106, 116, 116, 22, foot) + (f'<g class="key">{cap}</g>' if live else cap)

    said_x, said_y = 868, 282
    said = (
        f'<g class="said">{rect(said_x, said_y, 348, 78, 16, "#1d1a22", f"stroke=\"{EDGE}\"")}'
        f'<circle cx="{said_x + 41}" cy="{said_y + 39}" r="19" fill="{DONE}"/><path d="m{said_x + 33} {said_y + 40} 6 6 10.500-12" fill="none" stroke="#1d1a22" stroke-width="3.300"/>'
        f'{text("Клип сохранён", said_x + 76, said_y + 34, 20, 600)}{text("Counter-Strike 2 · 1:09 · 202 МБ", said_x + 76, said_y + 58, 15.5, 400, DIM)}</g>'
    )
    defs = (
        f'<radialGradient id="sun" cx="1092" cy="150" r="560" gradientUnits="userSpaceOnUse"><stop stop-color="{AMBER}" stop-opacity=".2"/><stop offset="1" stop-color="{AMBER}" stop-opacity="0"/></radialGradient>'
        f'<radialGradient id="flash"><stop stop-color="{AMBER}" stop-opacity=".55"/><stop offset="1" stop-color="{AMBER}" stop-opacity="0"/></radialGradient>'
        f'<linearGradient id="old" x1="{left}" x2="{left + 420}" gradientUnits="userSpaceOnUse"><stop stop-color="#fff" stop-opacity="0"/><stop offset="1" stop-color="#fff"/></linearGradient>'
        f'<mask id="fade" maskUnits="userSpaceOnUse" x="0" y="300" width="{now + 2}" height="340">{rect(0, 300, now + 2, 340, fill="url(#old)")}</mask>'
    )
    body = (
        rect(0, 0, W, 660, fill="url(#sun)")
        + pin(112, 206, 128) + text("Клипин", 178, 190, 138, 700, tracking=-0.045)
        + text("Момент уже случился. Теперь жми.", 66, 286, 36, 600, tracking=-0.02)
        + text("Комп помнит последние пять минут игры.", 66, 330, 22, 400, DIM)
        + text("Кнопка превращает их в клип.", 66, 360, 22, 400, DIM)
        + '<circle class="glow" cx="1158" cy="156" r="190" fill="url(#flash)"/>'
        + key(968, "4", "метка", False) + key(1100, "5", "клип", True) + said
        + f'<g mask="url(#fade)"><g class="tape"><g class="flow">{"".join(bars)}{clip}{"".join(drops)}</g></g></g>'
        + rect(now, middle - 84, 2, 168, 1, INK) + f'<circle class="beat" cx="{now + 1}" cy="{middle - 90}" r="6" fill="{TROUBLE}"/>'
        + text("5 минут назад", left, 632, 16, 500, FAINT) + text("сейчас", now + 2, 632, 16, 600, INK, "end")
    )
    picture("hero", W, 660, "Клипин: память игры течёт, метки падают на громкие моменты, Numpad 5 сохраняет клип", "".join(css), defs, body)


def lengths() -> None:
    """Четыре случая: от чего зависит длина клипа."""
    height, start, end, loop = 610, 470, 1112, 11.0
    second = (end - start) / 120
    css, rows = [], []

    def appear(name: str, at: float, hidden: str, ease: str, took: float) -> None:
        """Появилось, постояло, ушло вместе со всеми: картинка внизу страницы не должна отыграть без зрителя."""
        css.append(
            frames(name, loop, [(0, hidden), (at, f"{hidden};animation-timing-function:{ease}"), (at + took, "opacity:1;transform:none"), (loop - 0.5, "opacity:1;transform:none"), (loop - 0.1, "opacity:0;transform:none"), (loop, hidden)])
            + f".{name}{{animation:{name} {loop}s infinite}}"
        )

    def row(n: int, title: str, hint: str, length: str, spans: list[tuple[float, float, str]], pins: list[float], torn: bool = False, label: str = "") -> None:
        y, wait = 52 + n * 136, 0.3 + n * 0.6
        base = y + 58
        rows.append(text(title, 60, y + 53, 25, 600, tracking=-0.01) + text(hint, 60, y + 82, 17, 400, DIM))
        rows.append(rect(start, base - 22, end - start, 44, 12, "#1c1922"))
        # Рисуем с конца: добавка выезжает из-под обычного клипа.
        for k, (a, b, fill) in reversed(list(enumerate(spans))):
            x, w, name = end - a * second, (a - b) * second, f"r{n}{k}"
            appear(name, wait + k * 0.8, "opacity:1;transform:scaleX(0)", EASE, 0.8)
            css.append(f".{name}{{transform-origin:{x + w:.0f}px 0}}")
            words = text(label, x + w / 2, base + 6, 17, 600, INK, "middle") if label else ""
            rows.append(f'<g class="{name}">{rect(x, base - 22, w, 44, 12, fill)}{words}</g>')
        for k, ago in enumerate(pins):
            appear(f"p{n}{k}", wait + 0.3 + k * 0.14, "opacity:0;transform:translateY(-22px)", "cubic-bezier(.3,1.7,.5,1)", 0.45)
            rows.append(f'<g class="p{n}{k}">{pin(end - ago * second, base - 26, 30)}</g>')
        if torn:
            x = start + 172
            rows.append(f'<path d="M{x} {base - 30}l-9 15 9 15-9 15 9 15h13l-9-15 9-15-9-15 9-15z" fill="{GROUND}"/>')
        rows.append(text(length, end + 24, base + 9, 25, 700, AMBER, tracking=-0.01))
        if n < 3:
            rows.append(rect(60, y + 114, W - 120, 1, fill="#fff", extra='fill-opacity=".06"'))

    row(0, "Просто нажал", "Последние 45 секунд", "0:45", [(45, 0, AMBER)], [])
    row(1, "Перед этим было жарко", "Крики, взрывы и убийства тянут начало", "1:23", [(45, 0, AMBER), (83, 0, "#b87a26")], [12, 30, 52, 71])
    row(2, "Поставил метку сам", "Всё с метки до кнопки, без предела", "14:20", [(120, 0, AMBER)], [40, 108], True)
    row(3, "Забыл нажать", "Четыре убийства за раунд спасутся сами", "7 дней", [(66, 18, "#4c4656")], [58, 48, 37, 26], label="черновик")
    picture("lengths", W, height, "Длина клипа: обычный 45 секунд, цепочка событий до полутора минут, ручная метка без предела, забытое уходит в черновики", "".join(css), "", "".join(rows))


def tracks() -> None:
    """Три дорожки, как их видит монтажная программа."""
    height, start, end, loop = 464, 330, 1220, 8.0
    pitch, count = 9, int((end - start) / 9)
    css = [
        frames("head", loop, [(0, "transform:none"), (loop, f"transform:translateX({end - start}px)")]) + f".head{{animation:head {loop}s linear infinite}}",
        frames("mute", loop, [(0, "opacity:1"), (3.2, "opacity:1"), (3.4, "opacity:.16"), (7.2, "opacity:.16"), (7.4, "opacity:1"), (loop, "opacity:1")]) + f".mute{{animation:mute {loop}s infinite}}",
        frames("off", loop, [(0, "opacity:0"), (3.2, "opacity:0"), (3.4, "opacity:1"), (7.2, "opacity:1"), (7.4, "opacity:0"), (loop, "opacity:0")]) + f".off{{opacity:0;animation:off {loop}s infinite}}",
    ]
    lanes = [
        ("Игра и система", "всё, что звучит", AMBER, wave(count, 2, {12: 0.6, 34: 0.8, 38: 0.7, 61: 0.9, 80: 0.5}, 0.35), ""),
        ("Микрофон", "звучит в оба уха", DONE, wave(count, 9, {36: 0.9, 41: 0.8, 63: 1, 68: 0.7}, 0.07), ""),
        ("Discord", "можно заглушить", SKY, wave(count, 4, {8: 0.7, 20: 0.6, 39: 0.8, 47: 0.9, 65: 0.9, 88: 0.6}, 0.08), "mute"),
    ]
    body = []
    for n, (title, hint, color, bars, name) in enumerate(lanes):
        y = 46 + n * 130
        middle = y + 56
        body.append(rect(40, y, W - 80, 112, 18, SIDE))
        body.append(f'<circle cx="76" cy="{middle}" r="7" fill="{color}"/>' + text(title, 100, middle - 2, 23, 600) + text(hint, 100, middle + 25, 16.5, 400, DIM))
        lines = "".join(rect(start + i * pitch, middle - level * 42, 5, level * 84, 2.5) for i, level in enumerate(bars)).replace(f'fill="{RAISED}"', "")
        body.append(f'<g fill="{color}" class="{name}">{lines}</g>')
        if name:
            body.append(f'<g class="off">{rect(start + 330, middle - 19, 212, 38, 19, RAISED)}{text("друзья заглушены", start + 436, middle + 6, 17, 600, INK, "middle")}</g>')
    body.append(f'<g class="head">{rect(start - 1, 34, 2, 392, 1, INK)}<path d="M{start - 9} 26h18v9l-9 9-9-9z" fill="{INK}"/></g>')
    picture("tracks", W, height, "Три дорожки в одном файле: игра, микрофон и Discord", "".join(css), "", "".join(body))


def numbers() -> None:
    """Замеры из docs/feasibility.md."""
    cells = [
        ("5 мин", "всегда в памяти, и пока нет", "меток, диск не занят"),
        ("4%", "одного ядра процессора,", "когда пишется рабочий стол"),
        ("170 МБ", "памяти на рабочем столе:", "запись 162, сторож 8"),
        ("98,7", "из 100 по VMAF: на глаз", "не отличить от игры"),
        ("25–35%", "настолько легче файл,", "чем H.264 той же картинки"),
        ("1 с", "и запись снова идёт,", "если драйвер её уронил"),
    ]
    css, body = ["@keyframes rise{from{transform:translateY(16px)}}"], []
    for n, (big, first, second) in enumerate(cells):
        x, y = 60 + n % 3 * 400, 118 + n // 3 * 206
        css.append(f".c{n}{{animation:rise .7s {EASE} {n * 0.09:.2f}s backwards}}")
        body.append(f'<g class="c{n}">{text(big, x - 3, y, 76, 700, AMBER, tracking=-0.045)}{text(first, x, y + 42, 19, 400, DIM)}{text(second, x, y + 69, 19, 400, DIM)}</g>')
    body.append(rect(60, 218, W - 120, 1, fill="#fff", extra='fill-opacity=".08"'))
    picture("numbers", W, 430, "Замеры: 5 минут в памяти, 4% одного ядра, 170 МБ на рабочем столе, VMAF 98,7, файл легче на 25–35%, подъём за секунду", "".join(css), "", "".join(body))


hero()
lengths()
tracks()
numbers()
