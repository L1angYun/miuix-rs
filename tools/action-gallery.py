# SPDX-License-Identifier: GPL-3.0-only
"""将 --action-snapshots 输出的两组交互帧和实测网格宽度打包为离线对照页。"""

import argparse
import base64
import csv
import json
import struct
import zlib
from pathlib import Path

THEMES = ("light", "dark")
STAGES = {
    "home": "Home 已选中",
    **{
        f"{name}-{step}": f"{title} · {description}"
        for name, title in (("add", "Add"), ("image", "Image"))
        for step, description in [
            ("press", "按下"),
            ("release", "松开"),
            *[(f"{n:02}", f"松开后第 {n} 帧") for n in (3, 5, 8, 13, 36)],
        ]
    },
    "search": "点击恢复的搜索按钮，输入框获得焦点",
}


def png_uri(path):
    data = path.read_bytes()
    if not data.startswith(b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR"):
        raise ValueError(f"PNG 文件头无效：{path}")
    if data[16:24] != struct.pack(">II", 720, 1563):
        raise ValueError(f"截图尺寸应为 720 × 1563：{path}")
    pos, pixels = 8, False
    while pos + 12 <= len(data):
        size, kind = struct.unpack_from(">I4s", data, pos)
        end = pos + 8 + size
        if end + 4 > len(data):
            break
        if zlib.crc32(data[pos + 4 : end]) != struct.unpack_from(">I", data, end)[0]:
            raise ValueError(f"PNG 校验失败：{path}")
        pos = end + 4
        if kind == b"IDAT" and size:
            pixels = True
        if kind == b"IEND":
            if pixels and size == 0 and pos == len(data):
                return "data:image/png;base64," + base64.b64encode(data).decode("ascii")
            break
    raise ValueError(f"PNG 数据不完整：{path}")


def collect(folder):
    with (folder / "frames.csv").open(encoding="utf-8", newline="") as file:
        reader = csv.DictReader(file)
        if reader.fieldnames != ["theme", "stage", "frame", "bar_px", "action_px"]:
            raise ValueError("frames.csv 字段与导出器不匹配")
        rows = list(reader)
    expected = [(theme, key) for theme in THEMES for key in STAGES]
    if [(row["theme"], row["stage"]) for row in rows] != expected:
        raise ValueError("需要从 Home 到打开搜索的明暗两组完整记录")
    names = {f"{theme}-{stage}.png" for theme, stage in expected}
    actual = {p.name for p in folder.iterdir() if p.is_file() and p.suffix.lower() == ".png"}
    if actual != names:
        raise ValueError("截图文件与采样记录不符：" + "、".join(sorted(actual ^ names)))
    frames = []
    for light, dark in zip(rows[: len(STAGES)], rows[len(STAGES) :]):
        stage = light["stage"]
        number = int(light["frame"])
        if number != int(dark["frame"]) or (frames and number <= frames[-1]["number"]):
            raise ValueError(f"明暗采样时间不一致或帧序号错误：{stage}")
        pair = {"number": number, "title": STAGES[stage], "stage": stage}
        for row in (light, dark):
            theme = row["theme"]
            bar, action = row["bar_px"], row["action_px"]
            if stage != "search":
                bar, action = int(bar), int(action)
                if not 0 <= action < bar <= 720:
                    raise ValueError(f"网格宽度错误：{theme} / {stage}")
            elif bar or action:
                raise ValueError("搜索层不应记录底栏宽度")
            pair[theme] = {
                "image": png_uri(folder / f"{theme}-{stage}.png"),
                "bar": bar,
                "action": action,
            }
        frames.append(pair)
    return frames


PAGE = """<!doctype html>
<html lang="zh-CN">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width,initial-scale=1">
<meta http-equiv="Content-Security-Policy" content="default-src 'none'; img-src data:; style-src 'unsafe-inline'; script-src 'unsafe-inline'; base-uri 'none'">
<title>玻璃导航栏 · 搜索按钮过渡</title>
<style>
:root{color-scheme:light dark;--bg:#f3f4f6;--fg:#191c22;--muted:#566172;--paper:white;--blue:#1259bd;--line:#d6dce5}
@media(prefers-color-scheme:dark){:root{--bg:#111317;--fg:#f7f7fa;--muted:#b0bbcb;--paper:#24272d;--blue:#99beff;--line:#414854}}
*{box-sizing:border-box}body{margin:0;font:15px/1.55 MiSans,"Microsoft YaHei UI",sans-serif;background:var(--bg);color:var(--fg)}
main{width:min(94%,1392px);margin:auto;padding:24px 0}h1,h2,p,figure{margin:0}h1{font-size:clamp(23px,2.4vw,31px);line-height:1.35}
p,small,footer{font-size:14px;color:var(--muted)}header,nav,.status,.track,figcaption{display:flex;gap:10px;align-items:center}
header,.status,figcaption{justify-content:space-between;flex-wrap:wrap}nav{gap:4px;flex-wrap:wrap}
button{border:1px solid var(--line);border-radius:12px;background:var(--paper);color:inherit;font:inherit;padding:7px 15px;cursor:pointer}
button:focus-visible,input:focus-visible{outline:3px solid var(--blue);outline-offset:3px}
button:enabled:hover{border-color:var(--blue)}button[aria-pressed=true]{background:var(--blue);color:var(--paper);border-color:var(--blue)}
button:disabled{opacity:.42;cursor:default}.status{margin:22px 0 6px;font-variant-numeric:tabular-nums}
output{font-weight:600;color:var(--blue);font-size:17px}.track{margin-bottom:16px}.track button{font-size:14px;padding:5px 10px}
input{flex:1;min-width:20px;accent-color:var(--blue);cursor:pointer}
#grid{display:grid;grid-template-columns:1fr 1fr;gap:14px}figure{min-width:0}
figcaption{padding:0 3px 7px;font-weight:600}figcaption small{font-weight:400;font-variant-numeric:tabular-nums}
.crop{position:relative;overflow:hidden;aspect-ratio:720 / 176;border-radius:16px;box-shadow:0 0 0 1px var(--line)}
.crop img{position:absolute;width:100%;bottom:0}.search img{top:0;bottom:auto}
.whole{display:block;width:auto;height:clamp(340px,47vh,620px);max-width:100%;object-fit:contain;border-radius:10px;margin:17px auto}
footer{border-top:1px solid var(--line);padding:12px 0}
@media(max-width:700px){main{padding-top:14px}#grid{gap:12px;grid-template-columns:1fr 1fr}figure{display:contents}
figcaption{grid-column:span 2;padding:0}.crop{grid-column:span 2}.whole{grid-row:5;width:100%;height:auto;margin:3px auto 10px}
nav{width:100%}nav button{flex:1;padding:6px}.status{margin-top:14px;gap:2px}small{font-size:13px}}
</style>
</head>
<body>
<main>
<header>
<div><h1>玻璃导航栏的搜索按钮</h1><p>拖动进度条或按左右方向键，观察按钮收起和恢复时的底栏宽度。</p></div>
<nav aria-label="跳到阶段">
<button data-key="home">Home</button><button data-key="add">收起</button><button data-key="image">恢复</button><button data-key="search">搜索</button>
</nav>
</header>
<div class="status"><output id="label" for="slider" aria-live="polite"></output><small id="timing"></small></div>
<div class="track"><button id="back">上一帧</button><input type="range" aria-label="采样帧" id="slider" min="0" value="0" step="1"><button id="next">下一帧</button></div>
<section id="grid" aria-label="明暗主题局部放大和完整画面">
<figure id="light"><figcaption>浅色<small></small></figcaption><div class="crop"><img alt="浅色局部"></div><img class="whole" alt="浅色整页"></figure>
<figure id="dark"><figcaption>深色<small></small></figcaption><div class="crop"><img alt="深色局部"></div><img class="whole" alt="深色整页"></figure>
</section>
<footer>Rust 桌面示例 · 720 × 1563 像素 · 1.75 倍缩放。以 60 Hz 输入指针事件，选取 GPU 离屏渲染帧，未插帧。宽度取自变换后的玻璃网格，含抗锯齿边缘。末帧放大顶部搜索框。画面均来自本地演示，未使用上游原图或系统窗口截图。</footer>
</main>
<script>
const frames=__FRAMES__;
const $=s=>document.querySelector(s), slider=$('#slider'), end=frames.length-1;
const jumps=[...document.querySelectorAll('nav button')];
slider.max=end;
let index=0;
function show(i){
  index=Math.max(0, Math.min(end,i));
  const f=frames[index], search=f.stage==='search';
  slider.value=index;
  slider.setAttribute('aria-valuetext',f.title);
  $('#back').disabled=index===0;
  $('#next').disabled=index===end;
  $('#label').textContent=(index+1)+' / '+frames.length+'　'+f.title;
  $('#timing').textContent='渲染帧 '+f.number+' · 自 Home 起 '+Math.round((f.number-frames[0].number)*1000/60)+' ms';
  for(const button of jumps) button.setAttribute('aria-pressed',String(f.stage.split('-')[0]===button.dataset.key));
  for(const mode of ['light','dark']){
    const node=$('#'+mode), data=f[mode];
    node.querySelector('.crop').classList.toggle('search',search);
    node.querySelector('small').textContent=search?'搜索输入框已打开':'底栏 '+data.bar+' px　搜索按钮 '+(data.action?data.action+' px':'已隐藏');
    for(const image of node.querySelectorAll('img')) image.src=data.image;
  }
}
$('#back').onclick=()=>show(index-1);
$('#next').onclick=()=>show(index+1);
slider.oninput=()=>show(Number(slider.value));
for(const button of jumps) button.onclick=()=>show(frames.findIndex(f=>f.stage.startsWith(button.dataset.key)));
document.addEventListener('keydown',e=>{
  if(e.altKey||e.ctrlKey||e.metaKey||e.target===slider) return;
  const next={ArrowLeft:index-1,ArrowRight:index+1,Home:0,End:end}[e.key];
  if(next!==undefined){e.preventDefault();show(next)}
});
show(0);
</script>
</body>
</html>
"""


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("folder", type=Path)
    parser.add_argument("--html", type=Path, required=True)
    args = parser.parse_args()
    if args.html.suffix.lower() != ".html":
        parser.error("输出文件需使用 .html 扩展名")
    try:
        frames = collect(args.folder)
        payload = json.dumps(frames, ensure_ascii=False, separators=(",", ":"))
        args.html.parent.mkdir(parents=True, exist_ok=True)
        args.html.write_text(PAGE.replace("__FRAMES__", payload), encoding="utf-8")
    except (OSError, ValueError, TypeError, csv.Error) as err:
        parser.error(str(err))
    print(f"{len(frames)} 组明暗对照，共 {2 * len(frames)} 张截图，已写入 {args.html}")


if __name__ == "__main__":
    main()
