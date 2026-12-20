#!/usr/bin/env python3
"""Camera G 应用图标（黑色精装相册 + CG 烫金字母）的绘制脚本。

只在改图标时手动运行（不参与构建）：
    python tools/make-app-icon.py                 # 生成 src-tauri/icons/cg-album-master.png (1024)
    cargo tauri icon src-tauri/icons/cg-album-master.png -o src-tauri/icons

设计：
  · 圆角黑色皮面相册封面：暖黑渐变 + 微弱暖光；
  · 右侧 / 底部露出三层烫金书页，角落有柔和投影（告诉你是「相册」，不只是个黑色方块）；
  · 金色细线相框 + Georgia Bold 的 CG 字母（象牙 → 金箔渐变，带压印阴影）；
  · 一条细金线 + 菱形装饰，下方小字 CAMERA G。
颜色取自 dist/styles/tokens.css：void #0b0a09 / albumen #c99a5b / bone #ece4d6。
依赖：Pillow、numpy；字体使用 Windows 自带 Georgia / Georgia Bold。
"""
from __future__ import annotations

import argparse
import os

import numpy as np
from PIL import Image, ImageDraw, ImageFilter, ImageFont

S = 2048  # 先按 2 倍绘制再缩到 1024，圆角与细线边缘更平滑
K = S / 1024
HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.dirname(HERE)
DEFAULT_OUT = os.path.join(ROOT, 'src-tauri', 'icons', 'cg-album-master.png')
FONT_BOLD = r'C:\Windows\Fonts\georgiab.ttf'
FONT_REGULAR = r'C:\Windows\Fonts\georgia.ttf'


def lin_gradient(c0, c1, angle='diag'):
    y, x = np.mgrid[0:S, 0:S].astype(np.float32) / (S - 1)
    if angle == 'diag':
        t = np.clip(0.35 * x + 0.65 * y, 0, 1)
    elif angle == 'vert':
        t = np.clip(y, 0, 1)
    else:
        t = np.clip(x, 0, 1)
    arr = np.zeros((S, S, 4), dtype=np.float32)
    for i in range(3):
        arr[..., i] = c0[i] + (c1[i] - c0[i]) * t
    arr[..., 3] = 255
    return arr


def arr_to_img(arr):
    return Image.fromarray(np.clip(arr, 0, 255).astype(np.uint8), 'RGBA')


def rounded_mask(box, radius):
    m = Image.new('L', (S, S), 0)
    x0, y0, x1, y1 = [int(v * K) for v in box]
    ImageDraw.Draw(m).rounded_rectangle((x0, y0, x1, y1), radius=int(radius * K), fill=255)
    return m


def rounded_fill(base, box, radius, arr):
    layer = arr_to_img(arr) if not isinstance(arr, tuple) else Image.new('RGBA', (S, S), arr)
    layer.putalpha(rounded_mask(box, radius))
    return Image.alpha_composite(base, layer)


def rounded_stroke(base, box, radius, color, width):
    layer = Image.new('RGBA', (S, S), (0, 0, 0, 0))
    x0, y0, x1, y1 = [int(v * K) for v in box]
    ImageDraw.Draw(layer).rounded_rectangle(
        (x0, y0, x1, y1), radius=int(radius * K), outline=color, width=max(1, int(width * K))
    )
    return Image.alpha_composite(base, layer)


def draw_album():
    """画布 2048×2048 RGBA，透明背景。"""
    base = Image.new('RGBA', (S, S), (0, 0, 0, 0))

    # 右侧 / 底部露出的三层书页（由深到浅，最外层是古铜色封底，最里层是象牙书页）
    sheets = [
        ((88, 84, 988, 988), 200, (116, 97, 70), (58, 47, 32)),
        ((75, 72, 976, 976), 206, (192, 167, 123), (112, 92, 63)),
        ((62, 60, 964, 964), 211, (243, 232, 206), (186, 160, 117)),
    ]
    for box, rad, c0, c1 in sheets:
        base = rounded_fill(base, box, rad, lin_gradient(c0, c1, 'diag'))
        base = rounded_stroke(base, box, rad, (20, 16, 11, 100), 2)

    # 书页堆的柔和落影（在透明画布内，让图标在浅色背景上也不显生硬）
    sm = Image.new('L', (S, S), 0)
    ImageDraw.Draw(sm).rounded_rectangle(
        (int(66 * K), int(86 * K), int(978 * K), int(980 * K)), radius=int(200 * K), fill=110
    )
    shadow = Image.new('RGBA', (S, S), (0, 0, 0, 0))
    shadow.putalpha(sm.filter(ImageFilter.GaussianBlur(9 * K)))
    base = Image.alpha_composite(shadow, base)

    # 黑色封面：暖黑渐变 + 中央偏上的微弱暖光
    arr = lin_gradient((34, 30, 24), (5, 5, 5), 'diag')
    y, x = np.mgrid[0:S, 0:S].astype(np.float32) / (S - 1)
    glow = np.exp(-((x - 0.50) ** 2 + (y - 0.45) ** 2) / (2 * 0.33 ** 2))
    arr[..., 0] += glow * 22
    arr[..., 1] += glow * 14
    arr[..., 2] += glow * 7
    cover = (40, 42, 948, 950)
    base = rounded_fill(base, cover, 218, arr)
    base = rounded_stroke(base, cover, 218, (236, 228, 214, 24), 2.5)
    base = rounded_stroke(base, (50, 52, 938, 940), 208, (236, 228, 214, 12), 2)

    # 烫金细线相框（外粗内细）
    base = rounded_stroke(base, (110, 112, 878, 880), 150, (201, 154, 91, 100), 3.4)
    base = rounded_stroke(base, (130, 132, 858, 860), 134, (201, 154, 91, 42), 1.5)
    return base


def add_monogram(base, cy=470, font_size=500, tracking=6):
    """CG 字母：逐个排版加字距，垂直渐变填充（象牙 → 金箔），带压印阴影。"""
    font = ImageFont.truetype(FONT_BOLD, int(font_size * K))
    probe = ImageDraw.Draw(Image.new('L', (10, 10), 0))
    cbox = probe.textbbox((0, 0), 'C', font=font)
    gbox = probe.textbbox((0, 0), 'G', font=font)
    cw = probe.textlength('C', font=font)
    gw = probe.textlength('G', font=font)
    total_w = cw + gw + tracking * K
    bb = probe.textbbox((0, 0), 'CG', font=font)
    h = bb[3] - bb[1]
    start_x = (S - total_w) / 2 - cbox[0]
    top = cy * K - h / 2
    y = top - bb[1]
    mask = Image.new('L', (S, S), 0)
    d = ImageDraw.Draw(mask)
    d.text((start_x, y), 'C', font=font, fill=255)
    d.text((start_x + cw + tracking * K - gbox[0], y), 'G', font=font, fill=255)

    top_col = np.array([248, 238, 219], dtype=np.float32)
    mid_col = np.array([222, 190, 142], dtype=np.float32)
    bot_col = np.array([176, 132, 78], dtype=np.float32)
    arr = np.zeros((S, S, 4), dtype=np.float32)
    yy = np.arange(S, dtype=np.float32)[:, None]
    t = np.clip((yy - top) / h, 0, 1)
    col = np.where(
        t < 0.45,
        top_col + (mid_col - top_col) * (t / 0.45),
        mid_col + (bot_col - mid_col) * ((t - 0.45) / 0.55),
    )
    arr[..., :3] = col
    arr[..., 3] = 255
    letters = arr_to_img(arr)
    letters.putalpha(mask)

    # 压印阴影：字母向下偏移 7px、模糊后的暗影
    sh_layer = Image.new('RGBA', (S, S), (0, 0, 0, 0))
    sh_layer.paste(Image.new('RGBA', (S, S), (0, 0, 0, 130)), (0, int(7 * K)), mask.filter(ImageFilter.GaussianBlur(9 * K)))
    base = Image.alpha_composite(base, sh_layer)
    base = Image.alpha_composite(base, letters)

    # 装饰线 + 菱形 + 小字 CAMERA G
    layer = Image.new('RGBA', (S, S), (0, 0, 0, 0))
    d2 = ImageDraw.Draw(layer)
    oy = 760
    gold = (201, 154, 91, 160)
    d2.line((342 * K, oy * K, 486 * K, oy * K), fill=gold, width=int(2.2 * K))
    d2.line((538 * K, oy * K, 682 * K, oy * K), fill=gold, width=int(2.2 * K))
    d2.polygon(
        [(512 * K, (oy - 9) * K), (521 * K, oy * K), (512 * K, (oy + 9) * K), (503 * K, oy * K)],
        fill=(201, 154, 91, 230),
    )
    base = Image.alpha_composite(base, layer)

    f2 = ImageFont.truetype(FONT_REGULAR, int(41 * K))
    text = 'CAMERA G'
    spacing = 12 * K
    widths = [d2.textlength(ch, font=f2) for ch in text]
    tx = (S - (sum(widths) + spacing * (len(text) - 1))) / 2
    ty = 812 * K
    layer2 = Image.new('RGBA', (S, S), (0, 0, 0, 0))
    d3 = ImageDraw.Draw(layer2)
    for ch, w in zip(text, widths):
        d3.text((tx, ty), ch, font=f2, fill=(176, 160, 132, 235))
        tx += w + spacing
    return Image.alpha_composite(base, layer2)


def main():
    parser = argparse.ArgumentParser(description='Generate the Camera G album icon master PNG')
    parser.add_argument('--out', default=DEFAULT_OUT, help='master PNG path (1024×1024 RGBA)')
    args = parser.parse_args()
    icon = add_monogram(draw_album())
    # 把带落影的完整轮廓居中放入画布：四周留 ~2.7% 透明边距，避免底边书页 / 阴影被裁掉
    bbox = icon.getbbox()
    content = icon.crop(bbox)
    target = round(S * 0.946)
    scale = min(target / content.width, target / content.height)
    fitted = content.resize((round(content.width * scale), round(content.height * scale)), Image.LANCZOS)
    centered = Image.new('RGBA', (S, S), (0, 0, 0, 0))
    centered.alpha_composite(fitted, ((S - fitted.width) // 2, (S - fitted.height) // 2))
    master = centered.resize((1024, 1024), Image.LANCZOS)
    os.makedirs(os.path.dirname(os.path.abspath(args.out)), exist_ok=True)
    master.save(args.out, optimize=True)
    print(f'icon master saved: {args.out} ({master.width}×{master.height})')


if __name__ == '__main__':
    main()
