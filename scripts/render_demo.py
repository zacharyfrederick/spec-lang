#!/usr/bin/env python3
"""Generate `assets/demo.gif` and `assets/social-preview.png` for spec-lang.

Requires Pillow (`pip install pillow`). Uses macOS SF Mono / Menlo or falls back
to DejaVu Sans Mono on Linux.
"""

from __future__ import annotations

import os
from pathlib import Path
from typing import Sequence

from PIL import Image, ImageDraw, ImageFont

ROOT = Path(__file__).resolve().parent.parent
ASSETS = ROOT / "assets"
ASSETS.mkdir(parents=True, exist_ok=True)

# Catppuccin Mocha-inspired dark terminal palette
BG_OUTER = (13, 17, 23)        # GitHub dark canvas
BG_TERM = (24, 24, 37)         # Terminal window body
BG_BAR = (30, 30, 46)          # macOS titlebar
BORDER = (69, 71, 90)
TEXT = (205, 214, 244)
SUBTEXT = (147, 153, 178)
MUTED = (108, 112, 134)
GREEN = (166, 227, 161)
RED = (243, 139, 168)
YELLOW = (249, 226, 175)
BLUE = (137, 180, 250)
MAUVE = (203, 166, 247)
TEAL = (148, 226, 213)
PEACH = (250, 179, 135)
CYAN = (137, 220, 235)

TRAFFIC_RED = (255, 95, 86)
TRAFFIC_YELLOW = (255, 189, 46)
TRAFFIC_GREEN = (39, 201, 63)

Span = tuple[str, tuple[int, int, int]]


def load_font(candidates: Sequence[str], size: int) -> ImageFont.FreeTypeFont:
    for path in candidates:
        if os.path.exists(path):
            return ImageFont.truetype(path, size)
    return ImageFont.load_default()


MONO_CANDIDATES = (
    "/System/Library/Fonts/SFNSMono.ttf",
    "/System/Library/Fonts/Menlo.ttc",
    "/usr/share/fonts/truetype/dejavu/DejaVuSansMono.ttf",
)

SANS_CANDIDATES = (
    "/System/Library/Fonts/SFNS.ttf",
    "/System/Library/Fonts/HelveticaNeue.ttc",
    "/usr/share/fonts/truetype/dejavu/DejaVuSans-Bold.ttf",
)


def render_terminal_frame(
    lines: list[list[Span]],
    cursor: tuple[int, int] | None,
    width: int = 920,
    height: int = 565,
    title: str = "spec-lang — specc",
) -> Image.Image:
    img = Image.new("RGB", (width, height), BG_OUTER)
    draw = ImageDraw.Draw(img)

    pad = 16
    win_box = (pad, pad, width - pad, height - pad)
    bar_h = 38

    # Window card with rounded border
    draw.rounded_rectangle(win_box, radius=12, fill=BG_TERM, outline=BORDER, width=1)
    # Title bar (top rounded, flat bottom)
    draw.rounded_rectangle(
        (pad + 1, pad + 1, width - pad - 1, pad + bar_h),
        radius=11,
        fill=BG_BAR,
    )
    draw.rectangle(
        (pad + 1, pad + bar_h - 10, width - pad - 1, pad + bar_h),
        fill=BG_BAR,
    )
    draw.line(
        (pad + 1, pad + bar_h, width - pad - 1, pad + bar_h),
        fill=BORDER,
        width=1,
    )

    # Traffic lights
    cy = pad + bar_h // 2
    for idx, color in enumerate((TRAFFIC_RED, TRAFFIC_YELLOW, TRAFFIC_GREEN)):
        cx = pad + 22 + idx * 20
        draw.ellipse((cx - 6, cy - 6, cx + 6, cy + 6), fill=color)

    title_font = load_font(SANS_CANDIDATES, 13)
    tb = draw.textbbox((0, 0), title, font=title_font)
    tw = tb[2] - tb[0]
    draw.text(((width - tw) // 2, pad + 11), title, font=title_font, fill=SUBTEXT)

    font = load_font(MONO_CANDIDATES, 15)
    char_w = int(round(draw.textlength("M", font=font)))
    line_h = 22
    start_x = pad + 20
    start_y = pad + bar_h + 16

    max_lines = (height - pad - start_y - 12) // line_h
    visible = lines[-max_lines:]
    row_offset = len(lines) - len(visible)

    for r_idx, spans in enumerate(visible):
        x = start_x
        y = start_y + r_idx * line_h
        for text, color in spans:
            draw.text((x, y), text, font=font, fill=color)
            x += int(round(draw.textlength(text, font=font)))

    if cursor is not None:
        cur_row, cur_col = cursor
        vis_row = cur_row - row_offset
        if 0 <= vis_row < max_lines:
            cx = start_x + cur_col * char_w
            cy_top = start_y + vis_row * line_h + 2
            draw.rectangle(
                (cx, cy_top, cx + max(8, char_w - 1), cy_top + 17),
                fill=TEAL,
            )

    return img


def build_demo_gif() -> Path:
    prompt: list[Span] = [("$ ", GREEN)]
    prompt_len = 2

    steps: list[tuple[str, list[list[Span]], int]] = [
        (
            "specc verify examples/traffic_light.spec",
            [
                [
                    ("COUNTEREXAMPLE ", RED),
                    ("[examples/traffic_light.spec] in system `Intersection`:", TEXT),
                ],
                [
                    ("  violated invariant: ", SUBTEXT),
                    ("!(north_south == Green && east_west == Green)", YELLOW),
                ],
                [
                    ("  initial: ", SUBTEXT),
                    ("{ north_south: Red, east_west: Green }", TEXT),
                ],
                [
                    ("  step 1:  ", SUBTEXT),
                    ("north_south.TimerElapsed -> Green", PEACH),
                ],
                [
                    ("  reached: ", SUBTEXT),
                    ("{ north_south: Green, east_west: Green }", RED),
                ],
                [("verify failed: 1/1 spec(s) found violations", RED)],
                [],
            ],
            2200,
        ),
        (
            "specc verify examples/coordinated_intersection.spec",
            [
                [
                    ("verified: ", GREEN),
                    ("examples/coordinated_intersection.spec system ", TEXT),
                    ("`CoordinatedIntersection`", BLUE),
                ],
                [
                    ("          (", SUBTEXT),
                    ("4 reachable states, 0 violations", GREEN),
                    (")", SUBTEXT),
                ],
                [],
            ],
            1700,
        ),
        (
            "specc build examples/webhook_retrying.spec -o src/gen_spec.rs --holes src/holes.rs",
            [
                [
                    ("built (rust): ", GREEN),
                    ("examples/webhook_retrying.spec -> ", SUBTEXT),
                    ("src/gen_spec.rs", TEAL),
                ],
                [
                    ("scaffolded holes (rust): ", BLUE),
                    ("src/holes.rs", TEAL),
                ],
                [],
            ],
            1600,
        ),
        (
            "specc test --target python examples/webhook_retrying.spec",
            [
                [
                    ("test ok (python): ", GREEN),
                    ("examples/webhook_retrying.spec", TEXT),
                ],
                [
                    ("all 1 spec(s) compiled and passed (python)", GREEN),
                ],
            ],
            2600,
        ),
    ]

    frames: list[Image.Image] = []
    durations: list[int] = []

    history: list[list[Span]] = [
        [("# spec-lang: model-check invariants, then compile to Rust or Python", MUTED)],
    ]

    # Opening pause with blinking cursor
    cur_line = list(prompt)
    history.append(cur_line)
    frames.append(render_terminal_frame(history, (len(history) - 1, prompt_len)))
    durations.append(500)

    for cmd, output_lines, hold_ms in steps:
        # Type command in chunks of 3 chars for smooth, crisp GIF size
        typed = ""
        for i in range(0, len(cmd), 3):
            typed = cmd[: i + 3]
            history[-1] = prompt + [(typed, TEXT)]
            frames.append(
                render_terminal_frame(
                    history, (len(history) - 1, prompt_len + len(typed))
                )
            )
            durations.append(55)

        # Brief beat before pressing enter
        frames.append(
            render_terminal_frame(
                history, (len(history) - 1, prompt_len + len(cmd))
            )
        )
        durations.append(220)

        # Reveal output
        history.extend(output_lines)
        frames.append(render_terminal_frame(history, None))
        durations.append(hold_ms)

        # Next prompt if not final step
        if cmd != steps[-1][0]:
            history.append(list(prompt))
            frames.append(
                render_terminal_frame(history, (len(history) - 1, prompt_len))
            )
            durations.append(260)

    # Final blinking cursor frame on new prompt
    history.append([])
    history.append(list(prompt))
    frames.append(render_terminal_frame(history, (len(history) - 1, prompt_len)))
    durations.append(1200)

    # Convert to adaptive palette for sharp text and small file size
    paletted = [
        f.convert("P", palette=Image.Palette.ADAPTIVE, colors=128) for f in frames
    ]
    out_path = ASSETS / "demo.gif"
    paletted[0].save(
        out_path,
        save_all=True,
        append_images=paletted[1:],
        duration=durations,
        loop=0,
        optimize=True,
    )
    return out_path


def build_social_preview() -> Path:
    w, h = 1280, 640
    img = Image.new("RGB", (w, h), BG_OUTER)
    draw = ImageDraw.Draw(img)

    # Subtle vertical gradient
    for y in range(h):
        t = y / h
        r = int(13 + 12 * t)
        g = int(17 + 10 * t)
        b = int(23 + 22 * t)
        draw.line((0, y, w, y), fill=(r, g, b))

    # Top accent bar
    draw.rectangle((0, 0, w, 6), fill=TEAL)

    title_font = load_font(SANS_CANDIDATES, 62)
    subtitle_font = load_font(SANS_CANDIDATES, 26)
    pill_font = load_font(MONO_CANDIDATES, 17)
    code_font = load_font(MONO_CANDIDATES, 18)
    label_font = load_font(MONO_CANDIDATES, 15)

    # Header
    draw.text((72, 54), "spec-lang", font=title_font, fill=TEXT)
    draw.text(
        (74, 132),
        "Executable state-machine contracts for humans & AI agents.",
        font=subtitle_font,
        fill=SUBTEXT,
    )

    # Feature pills
    pills = [
        ("0 dependencies", GREEN),
        ("BFS model checker", YELLOW),
        ("Rust + Python 3.11+", BLUE),
        ("typed implement; holes", MAUVE),
    ]
    px = 74
    py = 186
    for text, color in pills:
        tw = int(round(draw.textlength(text, font=pill_font)))
        draw.rounded_rectangle(
            (px, py, px + tw + 26, py + 36),
            radius=18,
            fill=(30, 34, 52),
            outline=color,
            width=1,
        )
        draw.text((px + 13, py + 8), text, font=pill_font, fill=color)
        px += tw + 40

    # Left card: compact .spec file
    left_box = (72, 256, 650, 576)
    draw.rounded_rectangle(left_box, radius=14, fill=BG_TERM, outline=BORDER, width=1)
    draw.text((96, 274), "intersection.spec", font=label_font, fill=SUBTEXT)
    draw.line((73, 304, 649, 304), fill=BORDER, width=1)

    spec_lines: list[list[Span]] = [
        [("enum ", MAUVE), ("TrafficLight ", BLUE), ("{", TEXT)],
        [("    Red    ", TEXT), ("-> ", TEAL), ("Green  ", BLUE), ("on ", MAUVE), ("Timer,", TEXT)],
        [("    Green  ", TEXT), ("-> ", TEAL), ("Yellow ", BLUE), ("on ", MAUVE), ("Timer,", TEXT)],
        [("    Yellow ", TEXT), ("-> ", TEAL), ("Red    ", BLUE), ("on ", MAUVE), ("Timer,", TEXT)],
        [("}", TEXT)],
        [],
        [("invariant ", MAUVE), ("Intersection ", BLUE), ("{", TEXT)],
        [("    !(ns == ", TEXT), ("Green ", GREEN), ("&& ew == ", TEXT), ("Green", GREEN), (");", TEXT)],
        [("}", TEXT)],
    ]
    for idx, spans in enumerate(spec_lines):
        x = 96
        y = 322 + idx * 26
        for text, color in spans:
            draw.text((x, y), text, font=code_font, fill=color)
            x += int(round(draw.textlength(text, font=code_font)))

    # Right card: specc output
    right_box = (680, 256, 1208, 576)
    draw.rounded_rectangle(right_box, radius=14, fill=BG_TERM, outline=BORDER, width=1)
    draw.text((704, 274), "specc verify && specc build", font=label_font, fill=SUBTEXT)
    draw.line((681, 304, 1207, 304), fill=BORDER, width=1)

    out_lines: list[list[Span]] = [
        [("$ ", GREEN), ("specc verify intersection.spec", TEXT)],
        [("COUNTEREXAMPLE ", RED), ("in `Intersection`:", TEXT)],
        [("  step 1: ", SUBTEXT), ("ns.Timer -> Green", PEACH)],
        [("  reached: ", SUBTEXT), ("{ ns: Green, ew: Green }", RED)],
        [],
        [("$ ", GREEN), ("specc verify coordinated.spec", TEXT)],
        [("verified: ", GREEN), ("4 states, 0 violations", GREEN)],
        [],
        [("$ ", GREEN), ("specc build --target rust", TEXT)],
        [("built: ", GREEN), ("src/gen_spec.rs + src/holes.rs", TEAL)],
    ]
    for idx, spans in enumerate(out_lines):
        x = 704
        y = 320 + idx * 24
        for text, color in spans:
            draw.text((x, y), text, font=label_font, fill=color)
            x += int(round(draw.textlength(text, font=label_font)))

    out_path = ASSETS / "social-preview.png"
    img.save(out_path, optimize=True)
    return out_path


if __name__ == "__main__":
    gif = build_demo_gif()
    png = build_social_preview()
    print(f"Generated {gif} ({gif.stat().st_size:,} bytes)")
    print(f"Generated {png} ({png.stat().st_size:,} bytes)")
