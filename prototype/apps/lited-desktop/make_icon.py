#!/usr/bin/env python3
"""生成轻联 LiteLink 应用图标源图（1024x1024 PNG）。"""
import os
from PIL import Image, ImageDraw, ImageFont

SIZE = 1024
SS = 4  # 超采样倍数，先画大再缩小，得到平滑边缘
W = SIZE * SS

img = Image.new("RGBA", (W, W), (0, 0, 0, 0))
draw = ImageDraw.Draw(img)

# 1. 圆角方形背景 + 竖向渐变
radius = int(W * 0.22)
grad = Image.new("RGBA", (W, W), (0, 0, 0, 0))
gdraw = ImageDraw.Draw(grad)
top = (47, 107, 255)      # #2F6BFF
bottom = (91, 140, 255)   # #5B8CFF
for y in range(W):
    k = y / (W - 1)
    color = tuple(int(top[i] + (bottom[i] - top[i]) * k) for i in range(3)) + (255,)
    gdraw.line([(0, y), (W, y)], fill=color)

mask = Image.new("L", (W, W), 0)
ImageDraw.Draw(mask).rounded_rectangle([0, 0, W - 1, W - 1], radius=radius, fill=255)
img.paste(grad, (0, 0), mask)

# 2. 中央文字「轻」
text = "轻"
font = None
for path, index in [
    ("/System/Library/Fonts/PingFang.ttc", 4),
    ("/System/Library/Fonts/PingFang.ttc", 0),
    ("/System/Library/Fonts/STHeiti Medium.ttc", 0),
    ("/System/Library/Fonts/Hiragino Sans GB.ttc", 0),
]:
    if os.path.exists(path):
        try:
            font = ImageFont.truetype(path, int(W * 0.56), index=index)
            break
        except Exception:
            continue

if font is not None:
    bbox = draw.textbbox((0, 0), text, font=font)
    tw, th = bbox[2] - bbox[0], bbox[3] - bbox[1]
    pos = ((W - tw) / 2 - bbox[0], (W - th) / 2 - bbox[1])
    draw.text(pos, text, font=font, fill=(255, 255, 255, 255))
else:
    # 字体不可用时的兜底：画一个连接环
    cx, cy, r = W // 2, W // 2, int(W * 0.26)
    draw.ellipse([cx - r, cy - r, cx + r, cy + r], outline=(255, 255, 255, 255), width=int(W * 0.055))

# 3. 右下角高光装饰（会话指示点）
dot_r = int(W * 0.075)
dcx, dcy = int(W * 0.79), int(W * 0.79)
draw.ellipse([dcx - dot_r, dcy - dot_r, dcx + dot_r, dcy + dot_r], fill=(18, 183, 106, 255))
inner = int(dot_r * 0.42)
draw.ellipse([dcx - inner, dcy - inner, dcx + inner, dcy + inner], fill=(255, 255, 255, 255))

img = img.resize((SIZE, SIZE), Image.LANCZOS)
out = os.path.join(os.path.dirname(os.path.abspath(__file__)), "icon-source.png")
img.save(out)
print("written:", out)
