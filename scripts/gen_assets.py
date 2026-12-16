#!/usr/bin/env python3
"""Generate MemeCam's original placeholder assets (requires Pillow):

    python3 -m pip install pillow
    python3 scripts/gen_assets.py

Outputs (committed to the repo):
  assets/default_memes/*.png|*.gif + defaults.json  — starter meme set
  (hand-picked GIF/WebP/MP4 memes listed in MEDIA are committed, not generated)
  assets/ui/starting.png, no_camera.png, camera_lost.png — output placeholders
  assets/icon.png, packaging/windows/memecam.ico     — app icon

Everything is drawn from scratch with the bundled fonts (Ubuntu: Ubuntu Font
Licence, Noto Emoji: OFL); the MEDIA memes are copied in by hand.
"""
import json
import math
import os
from PIL import Image, ImageDraw, ImageFilter, ImageFont

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
FONTS = os.path.join(ROOT, "scripts", "fonts")
TEXT_FONT = os.path.join(FONTS, "Ubuntu-Light.ttf")
EMOJI_FONT = os.path.join(FONTS, "NotoEmoji-Regular.ttf")
OUT_MEMES = os.path.join(ROOT, "assets", "default_memes")
OUT_UI = os.path.join(ROOT, "assets", "ui")

W, H = 480, 360


def font(path, size):
    return ImageFont.truetype(path, size)


def gradient(w, h, top, bottom):
    img = Image.new("RGBA", (w, h))
    px = img.load()
    for y in range(h):
        t = y / max(1, h - 1)
        c = tuple(int(top[i] * (1 - t) + bottom[i] * t) for i in range(3)) + (255,)
        for x in range(w):
            px[x, y] = c
    return img


def rounded_mask(w, h, r):
    m = Image.new("L", (w, h), 0)
    ImageDraw.Draw(m).rounded_rectangle((0, 0, w - 1, h - 1), r, fill=255)
    return m


def centered_text(draw, cx, cy, text, fnt, fill, stroke=0, stroke_fill=(0, 0, 0)):
    box = draw.textbbox((0, 0), text, font=fnt, stroke_width=stroke)
    tw, th = box[2] - box[0], box[3] - box[1]
    draw.text((cx - tw / 2 - box[0], cy - th / 2 - box[1]), text, font=fnt, fill=fill, stroke_width=stroke, stroke_fill=stroke_fill)


def fit_font(draw, text, path, max_w, start):
    size = start
    while size > 12:
        f = font(path, size)
        box = draw.textbbox((0, 0), text, font=f, stroke_width=max(2, size // 12))
        if box[2] - box[0] <= max_w:
            return f
        size -= 2
    return font(path, size)


def card(emoji, caption, top, bottom, emoji_scale=1.0, angle=0.0, glow=None):
    """A meme card: rounded gradient panel, big emoji glyph, meme-style caption."""
    base = Image.new("RGBA", (W, H), (0, 0, 0, 0))
    panel = gradient(W, H, top, bottom)
    base.paste(panel, (0, 0), rounded_mask(W, H, 36))
    # Emoji glyph rendered big, white with dark outline, optional rotation.
    size = int(190 * emoji_scale)
    glyph = Image.new("RGBA", (W, W), (0, 0, 0, 0))
    gd = ImageDraw.Draw(glyph)
    ef = font(EMOJI_FONT, size)
    centered_text(gd, W / 2, W / 2, emoji, ef, (255, 255, 255, 255), stroke=6, stroke_fill=(30, 30, 40, 255))
    if angle:
        glyph = glyph.rotate(angle, resample=Image.BICUBIC, center=(W / 2, W / 2 + size * 0.3))
    if glow:
        halo = glyph.split()[3].filter(ImageFilter.GaussianBlur(14))
        glow_img = Image.new("RGBA", (W, W), glow + (0,))
        glow_img.putalpha(halo)
        base.alpha_composite(glow_img, (0, -int(W / 2 - H * 0.42)))
    base.alpha_composite(glyph, (0, -int(W / 2 - H * 0.42)))
    d = ImageDraw.Draw(base)
    f = fit_font(d, caption, TEXT_FONT, W - 40, 58)
    centered_text(d, W / 2, H - 52, caption, f, (255, 255, 255, 255), stroke=max(3, f.size // 10), stroke_fill=(0, 0, 0, 255))
    return base


def save_png(img, name):
    img.save(os.path.join(OUT_MEMES, name), optimize=True)


def save_gif(frames, name, ms):
    # GIF has 1-bit transparency; composite on the card (opaque except corners).
    conv = []
    for f in frames:
        alpha = f.split()[3].point(lambda a: 255 if a > 128 else 0)
        p = f.convert("RGB").convert("P", palette=Image.ADAPTIVE, colors=255)
        p.paste(255, mask=Image.eval(alpha, lambda a: 255 - a))
        p.info["transparency"] = 255
        conv.append(p)
    conv[0].save(os.path.join(OUT_MEMES, name), save_all=True, append_images=conv[1:], duration=ms, loop=0, transparency=255, disposal=2, optimize=False)


MEMES = [
    # (file, name, emoji, caption, colours, trigger)
    ("happy.png", "Joy", "😀", "SO GOOD!", ((255, 200, 40), (255, 120, 30)), {"type": "emotion", "emotion": "happy", "min_confidence": 0.6}),
    ("sad.png", "Sadness", "😢", "OH WELL...", ((90, 130, 220), (40, 60, 140)), {"type": "emotion", "emotion": "sad", "min_confidence": 0.5}),
    ("angry.png", "Anger", "😠", "I'M CALM!", ((230, 60, 50), (120, 20, 30)), {"type": "emotion", "emotion": "angry", "min_confidence": 0.5}),
    ("thumbs_up.png", "Like", "👍", "LIKE!", ((60, 200, 120), (20, 120, 80)), {"type": "gesture", "gesture": "thumbs_up"}),
    ("thumbs_down.png", "Dislike", "👎", "NOPE", ((120, 120, 130), (60, 60, 70)), {"type": "gesture", "gesture": "thumbs_down"}),
    ("peace.png", "Peace sign", "✌", "PEACE!", ((150, 90, 230), (80, 40, 160)), {"type": "gesture", "gesture": "peace"}),
    ("fist.png", "Stay strong", "✊", "STAY STRONG!", ((240, 140, 40), (170, 60, 20)), {"type": "gesture", "gesture": "fist"}),
    ("ok.png", "All good", "👌", "ALL GOOD", ((40, 180, 220), (20, 100, 160)), {"type": "gesture", "gesture": "ok"}),
    ("heart.png", "Love", "❤", "LOVE YOU ALL!", ((255, 90, 130), (200, 30, 80)), {"type": "gesture", "gesture": "heart"}),
    ("brb.png", "Be right back", "🚶", "BE RIGHT BACK", ((70, 70, 90), (30, 30, 45)), {"type": "no_face"}),
]

ANIMATED = [
    ("surprised.gif", "Surprise", "😮", "WHAT?!", ((250, 230, 80), (240, 150, 40)), {"type": "emotion", "emotion": "surprised", "min_confidence": 0.5}, "pulse"),
    ("open_palm.gif", "Hello", "✋", "HELLO!", ((255, 170, 190), (220, 80, 130)), {"type": "gesture", "gesture": "open_palm"}, "wave"),
]

# Hand-picked memes (GIF/WebP/MP4) committed as-is. They come first in
# defaults.json, so each one is the primary meme for its emotion/gesture; the
# generated cards above stay as alternatives.
MEDIA = [
    # (file, name, trigger, video settings or None)
    ("happy.mp4", "Happy", {"type": "emotion", "emotion": "happy", "min_confidence": 0.6}, {"trim_start_ms": 0, "trim_end_ms": 2860, "speed": 1.0, "chroma_key": None}),
    ("sad.mp4", "Sad", {"type": "emotion", "emotion": "sad", "min_confidence": 0.6}, {"trim_start_ms": 0, "trim_end_ms": 3010, "speed": 1.0, "chroma_key": None}),
    ("angry.webp", "Angry", {"type": "emotion", "emotion": "angry", "min_confidence": 0.6}, None),
    ("surprised.mp4", "Wow", {"type": "emotion", "emotion": "surprised", "min_confidence": 0.6}, {"trim_start_ms": 0, "trim_end_ms": 2130, "speed": 1.0, "chroma_key": None}),
    ("thumbs_up.webp", "Thumbs up", {"type": "gesture", "gesture": "thumbs_up"}, None),
    ("thumbs_down.webp", "Thumbs down", {"type": "gesture", "gesture": "thumbs_down"}, None),
    ("open_palm.mp4", "Hi", {"type": "gesture", "gesture": "open_palm"}, {"trim_start_ms": 0, "trim_end_ms": 240, "speed": 1.0, "chroma_key": None}),
    ("peace.mp4", "Peace", {"type": "gesture", "gesture": "peace"}, {"trim_start_ms": 0, "trim_end_ms": 360, "speed": 1.0, "chroma_key": None}),
    ("fist.webp", "Punch", {"type": "gesture", "gesture": "fist"}, None),
    ("heart.webp", "Heart", {"type": "gesture", "gesture": "heart"}, None),
    ("scuba.gif", "Scuba cat", {"type": "gesture", "gesture": "scuba"}, None),
    ("pray.webp", "Stay calm", {"type": "gesture", "gesture": "pray"}, None),
]


def generate_memes():
    os.makedirs(OUT_MEMES, exist_ok=True)
    defaults = []
    for file, name, trig, video in MEDIA:
        assert os.path.exists(os.path.join(OUT_MEMES, file)), f"missing {file}"
        entry = {"file": file, "name": name, "triggers": [trig]}
        if video:
            entry["video"] = video
        defaults.append(entry)
    for file, name, emoji, caption, (top, bottom), trig in MEMES:
        save_png(card(emoji, caption, top, bottom), file)
        defaults.append({"file": file, "name": name, "triggers": [trig]})
    for file, name, emoji, caption, (top, bottom), trig, anim in ANIMATED:
        frames = []
        n = 12
        for i in range(n):
            t = i / n
            if anim == "pulse":
                frames.append(card(emoji, caption, top, bottom, emoji_scale=1.0 + 0.18 * math.sin(t * 2 * math.pi), glow=(255, 255, 255)))
            else:
                frames.append(card(emoji, caption, top, bottom, angle=22 * math.sin(t * 2 * math.pi)))
        save_gif(frames, file, 80)
        defaults.append({"file": file, "name": name, "triggers": [trig]})
    # Manual-only meme (no trigger) to show the "manual" group.
    save_png(card("🎉", "HOORAY!", (255, 100, 180), (120, 60, 220)), "party.png")
    defaults.append({"file": "party.png", "name": "Party", "triggers": []})
    with open(os.path.join(OUT_MEMES, "defaults.json"), "w", encoding="utf-8") as f:
        json.dump({"version": 1, "memes": defaults}, f, ensure_ascii=False, indent=2)


def screen(text, sub, size=(1280, 720), icon="🎭"):
    img = gradient(size[0], size[1], (35, 30, 60), (15, 15, 25))
    d = ImageDraw.Draw(img)
    centered_text(d, size[0] / 2, size[1] * 0.38, icon, font(EMOJI_FONT, 150), (255, 210, 60, 255))
    centered_text(d, size[0] / 2, size[1] * 0.62, text, font(TEXT_FONT, 64), (255, 255, 255, 255))
    centered_text(d, size[0] / 2, size[1] * 0.73, sub, font(TEXT_FONT, 30), (190, 190, 210, 255))
    return img


def generate_ui():
    os.makedirs(OUT_UI, exist_ok=True)
    screen("MemeCam запускається…", "Starting…").save(os.path.join(OUT_UI, "starting.png"), optimize=True)
    screen("Камеру не знайдено", "Підключіть камеру або виберіть файл у MemeCam", icon="📷").save(os.path.join(OUT_UI, "no_camera.png"), optimize=True)
    banner = Image.new("RGBA", (900, 110), (0, 0, 0, 0))
    banner.paste(gradient(900, 110, (200, 50, 40), (140, 30, 30)), (0, 0), rounded_mask(900, 110, 30))
    d = ImageDraw.Draw(banner)
    centered_text(d, 450, 55, "⚠ Камера відключена — перепідключення…", font(TEXT_FONT, 40), (255, 255, 255, 255))
    banner.save(os.path.join(OUT_UI, "camera_lost.png"), optimize=True)


def generate_icon():
    s = 256
    img = Image.new("RGBA", (s, s), (0, 0, 0, 0))
    img.paste(gradient(s, s, (255, 190, 40), (240, 90, 60)), (0, 0), rounded_mask(s, s, 56))
    d = ImageDraw.Draw(img)
    centered_text(d, s / 2, s / 2, "🎭", font(EMOJI_FONT, 170), (255, 255, 255, 255), stroke=5, stroke_fill=(60, 30, 20, 255))
    img.save(os.path.join(ROOT, "assets", "icon.png"))
    os.makedirs(os.path.join(ROOT, "packaging", "windows"), exist_ok=True)
    img.save(os.path.join(ROOT, "packaging", "windows", "memecam.ico"), sizes=[(16, 16), (24, 24), (32, 32), (48, 48), (64, 64), (128, 128), (256, 256)])


if __name__ == "__main__":
    generate_memes()
    generate_ui()
    generate_icon()
    print("assets generated")
