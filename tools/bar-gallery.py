# SPDX-License-Identifier: GPL-3.0-only
"""将 Rust 桌面版的底栏截图打包为可离线查看的单页 HTML。"""
import argparse
import base64
import itertools
import json
import struct
import zlib
from pathlib import Path


THEMES = ("light", "dark")
BARS = {"glass": "玻璃悬浮", "original": "原版悬浮", "docked": "普通贴底"}
STAGES = {
    "idle": ("初始", "Home 已选中"),
    "press": ("按下", "按住第二项 Icon"),
    "release": ("松开", "在 Icon 上松开"),
    "early": ("前段", "松开后 5/60 秒"),
    "middle": ("中段", "松开后 12/60 秒"),
    "settled": ("稳定", "松开后 60/60 秒，停留在 Icon"),
    "restored": ("返回", "回到 Home 后 60/60 秒"),
}


VISIBILITY = {
    "idle": ("初始", "Home 已选中，三种底栏均已展开"),
    "closing": ("收起", "隐藏后 50 毫秒，底部边缘保持固定"),
    "fading": ("渐隐", "隐藏后 100 毫秒，比较底栏剩余高度和透明度"),
    "hidden": ("隐藏", "隐藏后 600 毫秒，检查底栏是否残留"),
    "opening": ("展开", "显示后 100 毫秒，从底边向上展开"),
    "shown": ("显示", "显示后 600 毫秒，恢复初始高度"),
    "changing": ("换样式", "切换后 100 毫秒，普通栏从顶部展开或收起"),
    "changed": ("新样式", "两种悬浮栏已切到普通栏，普通栏已切到玻璃悬浮"),
    "returning": ("切回", "切回后 100 毫秒，检查两种样式重叠处"),
    "restored": ("复原", "切回后 600 毫秒，比较初始画面"),
}


def check_png(data, path):
    if not data.startswith(b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR"):
        raise ValueError(f"PNG 文件头无效：{path}")
    if data[16:24] != struct.pack(">II", 720, 1563):
        raise ValueError(f"截图应为 720 × 1563 像素：{path}")
    # Reject truncated or damaged captures before publishing an offline copy.
    pos = 8
    pixels = False
    while pos + 12 <= len(data):
        size, kind = struct.unpack_from(">I4s", data, pos)
        end = pos + 8 + size
        if end + 4 > len(data):
            break
        if zlib.crc32(data[pos + 4:end]) != struct.unpack_from(">I", data, end)[0]:
            raise ValueError(f"PNG 校验失败：{path}")
        pos = end + 4
        if kind == b"IDAT" and size:
            pixels = True
        if kind == b"IEND":
            if pixels and size == 0 and pos == len(data):
                return
            break
    raise ValueError(f"PNG 数据不完整：{path}")


def collect(folder, stages=STAGES):
    names = ["-".join(key) for key in itertools.product(THEMES, BARS, stages)]
    expected = {name + ".png" for name in names}
    found = {p.name for p in folder.iterdir() if p.is_file() and p.suffix.lower() == ".png"}
    if found != expected:
        errors = [f"需要 {len(expected)} 张 PNG，找到 {len(found)} 张"]
        if expected - found:
            errors.append("缺少 " + "、".join(sorted(expected - found)))
        if found - expected:
            errors.append("多出 " + "、".join(sorted(found - expected)))
        raise ValueError("。".join(errors))
    images = {}
    for name in names:
        path = folder / (name + ".png")
        data = path.read_bytes()
        check_png(data, path)
        images[name] = "data:image/png;base64," + base64.b64encode(data).decode("ascii")
    return images


PAGE = """<!doctype html>
<html lang="zh-CN" data-theme="light">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<meta http-equiv="Content-Security-Policy" content="default-src 'none'; img-src data:; style-src 'unsafe-inline'; script-src 'unsafe-inline'; base-uri 'none'">
<title>Miuix · __TITLE__</title>
<style>
:root {
  color-scheme:light; --bg:#f4f5f7; --paper:#fff; --ink:#171a20; --sub:#5c6675;
  --tray:#e6e9ef; --line:#dce0e7; --blue:#155dc8; --ring:#3178ee; --hover:#ffffff96;
}
:root[data-theme=dark] {
  color-scheme:dark; --bg:#131417; --paper:#26282d; --ink:#f4f5f7; --sub:#b5bdcb;
  --tray:#1d1f24; --line:#353941; --blue:#91bcff; --ring:#70a6ff; --hover:#ffffff0e;
}
* {box-sizing:border-box}
body {margin:0;background:var(--bg);color:var(--ink);font:15px/1.5 MiSans,"Microsoft YaHei UI",sans-serif}
main {width:min(94%,1440px);margin:auto;padding:clamp(20px,5vh,60px) 0 24px}
header,nav,.row,footer,figcaption,.group {display:flex;align-items:center;gap:12px}
header,.row,footer,figcaption {justify-content:space-between;flex-wrap:wrap}
h1 {margin:0;font-size:clamp(23px,2.4vw,32px);line-height:1.35}
p {margin:6px 0 0}
small,p,footer {font-size:14px;color:var(--sub)}
button {font:inherit;color:inherit;cursor:pointer;border:0;background:none;padding:0}
button:focus-visible,#scroll:focus-visible {outline:3px solid var(--ring);outline-offset:2px}
button:disabled {opacity:.35;cursor:default}
svg {width:18px;height:18px;vertical-align:middle;fill:none;stroke:currentColor;stroke-width:1.75;stroke-linecap:round;stroke-linejoin:round}
.group {padding:4px;gap:2px;background:var(--tray);border-radius:15px}
.group button,.action {padding:9px 14px;border-radius:11px}
.group button {display:inline-flex;gap:6px;justify-content:center;align-items:center;white-space:nowrap}
.group button:hover,.action:enabled:hover {background:var(--hover)}
.group button[aria-pressed=true] {background:var(--paper);color:var(--blue);font-weight:600;box-shadow:0 1px 4px #17233a15}
#stages {margin:28px 0 12px}
#stages button {flex:1}
#stages button[aria-pressed=true] {color:white;background:#1765d7}
.readout {display:flex;align-items:center;gap:12px}
.index {font-variant-numeric:tabular-nums;color:var(--blue);font-weight:600}
.action {background:var(--tray);padding:7px 12px}
.steps {display:flex;gap:6px}
#grid {display:grid;grid-template-columns:repeat(3,minmax(0,1fr));gap:20px;margin:26px auto 0}
#grid[data-view=phone] {max-width:clamp(690px,calc(138vh - 410px),1160px)}
figure {margin:0;min-width:0}
figcaption {padding:0 3px 10px;gap:6px}
figcaption strong {font-size:17px}
figcaption small {margin-right:auto}
.zoom {color:var(--sub);font-size:13px;cursor:zoom-in;min-height:26px}
.zoom:hover {color:var(--blue)}
.zoom svg {width:16px;height:16px;margin-left:4px;vertical-align:-3px}
.preview {display:block;width:100%;position:relative;overflow:hidden;cursor:zoom-in;border-radius:18px;
  aspect-ratio:720/280;box-shadow:0 0 0 1px var(--line),0 5px 18px #18264208;background:var(--paper)}
.preview:hover {box-shadow:0 0 0 2px var(--ring)}
.preview img {position:absolute;bottom:0;left:0;width:100%;height:auto;display:block}
#grid[data-view=phone] .preview {aspect-ratio:720/1563}
footer {border-top:1px solid var(--line);margin-top:24px;padding-top:16px;gap:8px}
kbd {font:inherit;padding:1px 6px;border:1px solid var(--line);border-radius:5px;background:var(--paper)}
dialog {color:inherit;background:var(--paper);padding:0;border:0;border-radius:18px;
  width:744px;max-width:96vw;max-height:94vh;max-height:94dvh}
dialog::backdrop {background:#0a101bcc}
dialog[open] {display:flex;flex-direction:column}
body:has(dialog[open]) {overflow:hidden}
dialog header,dialog .row {padding:10px 14px;gap:8px;flex-shrink:0}
dialog header {border-bottom:1px solid var(--line)}
#scroll {overflow:auto;overscroll-behavior:contain;min-height:0;outline-offset:-3px}
#scroll img {display:block;margin:auto;width:720px;height:1563px;max-width:none}
dialog .row {border-top:1px solid var(--line)}
#detail {flex:1;min-width:0}
#close {margin-left:auto}
@media (prefers-reduced-motion:no-preference) {
  .preview,button {transition:box-shadow .15s,background-color .15s}
}
@media (max-width:920px) {
  main {width:auto;padding:20px 16px}
  header {align-items:start}
  #grid {gap:12px}
  .group button {padding:8px 10px}
  #stages {margin-top:18px}
  .zoom {font-size:0}
}
@media (max-width:720px) {
  body {font-size:14px}
  p,footer,small {font-size:13px}
  nav {width:100%;gap:6px;flex-wrap:wrap;justify-content:space-between}
  .group button {min-height:36px;padding:7px 9px}
  #stages {gap:0}
  #stages[data-type=visibility] {display:grid;grid-template-columns:repeat(5,minmax(0,1fr));row-gap:3px}
  #stages button {padding:7px 0;font-size:13px}
  .readout {gap:8px}
  #grid {grid-template-columns:1fr;margin-top:18px;gap:18px}
  #grid[data-view=phone] {max-width:360px}
  figcaption {padding-bottom:6px}
  figcaption strong {font-size:15px}
  .zoom {font-size:13px}
  .desktop {display:none}
  .preview {border-radius:14px}
  .action {padding:8px 10px}
  dialog header,dialog .row {padding:8px;gap:4px}
  dialog .group button {padding-inline:7px}
}
@media (max-width:375px) {
  main {padding-inline:10px}
  #theme svg {display:none}
  .group button {padding-inline:6px}
  dialog .group button {padding-inline:4px;font-size:13px}
}
</style>
</head>
<body>
<main>
  <header>
    <div>
      <h1>Miuix · __TITLE__</h1>
      <p>__DESCRIPTION__</p>
    </div>
    <nav aria-label="预览设置">
      <div class="group" id="theme" role="group" aria-label="明暗主题">
        <button value="light"><svg viewBox="0 0 24 24" aria-hidden="true"><circle cx="12" cy="12" r="4"/><path d="M12 2v2m0 16v2M2 12h2m16 0h2M5 5l1.4 1.4m11.2 11.2L19 19M5 19l1.4-1.4M17.6 6.4 19 5"/></svg>浅色</button>
        <button value="dark"><svg viewBox="0 0 24 24" aria-hidden="true"><path d="M21 13a9 9 0 1 1-10-10 7.5 7.5 0 0 0 10 10Z"/></svg>深色</button>
      </div>
      <div class="group" id="view" role="group" aria-label="画面范围">
        <button value="crop">底栏放大</button><button value="phone">整机</button>
      </div>
    </nav>
  </header>
  <div id="stages" data-type="__MODE__" class="group" role="group" aria-label="交互阶段"></div>
  <div class="row">
    <div class="readout" role="status"><span class="index"></span><span id="note"></span></div>
    <div class="steps">
      <button class="action" data-step="-1" aria-label="上一阶段">←</button>
      <button class="action" data-step="1" aria-label="下一阶段">→</button>
    </div>
  </div>
  <section id="grid" aria-label="三种底栏同步对照"></section>
  <footer>
    <span>Rust 桌面版离屏渲染 · __COUNT__ 张 PNG · 720 × 1563 像素<br>按交互阶段取样，时间间隔不同。</span>
    <span class="desktop"><kbd>←</kbd> <kbd>→</kbd> 切换阶段　<kbd>1</kbd> 至 <kbd>3</kbd> 查看原图</span>
  </footer>
</main>
<dialog aria-label="单栏原图">
  <header>
    <div id="bars" class="group" role="group" aria-label="原图样式"></div>
    <button id="close" class="action" autofocus>关闭</button>
  </header>
  <div id="scroll" tabindex="0" aria-label="原始尺寸截图，可滚动查看"><img alt="" width="720" height="1563"></div>
  <div class="row">
    <small id="detail" role="status"></small>
    <div class="steps">
      <button class="action" data-step="-1" aria-label="上一阶段">←</button>
      <button class="action" data-step="1" aria-label="下一阶段">→</button>
    </div>
  </div>
</dialog>
<script>
const images = __IMAGES__;
const bars = Object.entries(__BARS__);
const stages = Object.entries(__STAGES__);
const $ = selector => document.querySelector(selector);
const dialog = $('dialog'), grid = $('#grid'), viewport = $('#scroll');
const theme = $('#theme'), view = $('#view');
let phase = 0, mode = 'light', scope = 'crop', column = 0;

function choose(group, value) {
  for (const b of group.children) b.setAttribute('aria-pressed', b.value === value);
}
function addButton(group, value, label, action) {
  const b = document.createElement('button');
  b.value = value;
  b.textContent = label;
  b.onclick = action;
  group.append(b);
}
function showOriginal(i, event) {
  column = i;
  const img = grid.children[i].querySelector('img');
  const frame = img.parentElement.getBoundingClientRect();
  const picture = img.getBoundingClientRect();
  const pointer = event && event.detail;
  const x = pointer ? event.clientX : frame.left + frame.width / 2;
  const y = pointer ? event.clientY : frame.top + frame.height / 2;
  updateOriginal();
  if (dialog.open) return;
  dialog.showModal();
  viewport.scrollTo((x - picture.left) / picture.width * 720 - viewport.clientWidth / 2,
                    (y - picture.top) / picture.height * 1563 - viewport.clientHeight / 2);
}
function updateOriginal() {
  const source = grid.children[column].querySelector('img');
  const full = $('#scroll img');
  full.alt = source.alt;
  full.src = source.src;
  choose($('#bars'), bars[column][0]);
  $('#detail').textContent = full.alt + ' · ' + stages[phase][1][1] + ' · 720 × 1563';
}
function render() {
  const [key, [label, note]] = stages[phase];
  document.documentElement.dataset.theme = mode;
  grid.dataset.view = scope;
  choose(theme, mode);
  choose(view, scope);
  choose($('#stages'), key);
  $('.index').textContent = (phase + 1) + ' / ' + stages.length;
  $('#note').textContent = note;
  for (const b of document.querySelectorAll('[data-step]')) {
    b.disabled = !stages[phase + Number(b.dataset.step)];
  }
  bars.forEach(([bar, title], i) => {
    const img = grid.children[i].querySelector('img');
    img.alt = [title, mode === 'light' ? '浅色' : '深色', label].join(' · ');
    const id = [mode, bar, key].join('-');
    if (img.dataset.frame !== id) {
      img.dataset.frame = id;
      img.src = images[id];
    }
    img.parentElement.setAttribute('aria-label', '查看原图 · ' + img.alt);
  });
  if (dialog.open) updateOriginal();
}
function seek(i) {
  if (!stages[i]) return;
  phase = i;
  render();
  if ($('#stages').contains(document.activeElement)) $('#stages').children[i].focus();
}
for (const b of theme.children) b.onclick = () => { mode = b.value; render(); };
for (const b of view.children) b.onclick = () => { scope = b.value; render(); };
for (const b of document.querySelectorAll('[data-step]')) {
  b.onclick = () => seek(phase + Number(b.dataset.step));
}
stages.forEach(([key, [name]], i) => addButton($('#stages'), key, name, () => seek(i)));
bars.forEach(([bar, title], i) => {
  addButton($('#bars'), bar, title, () => showOriginal(i));
  const figure = document.createElement('figure');
  figure.innerHTML = '<figcaption><strong></strong><small></small><button class="zoom">查看原图<svg viewBox="0 0 24 24" aria-hidden="true"><circle cx="10" cy="10" r="7"/><path d="m15 15 6 6M7 10h6m-3-3v6"/></svg></button></figcaption><button class="preview"><img alt="" width="720" height="1563"></button>';
  figure.querySelector('strong').textContent = title;
  figure.querySelector('small').textContent = bar[0].toUpperCase() + bar.slice(1);
  figure.querySelector('.preview').onclick = e => showOriginal(i, e);
  figure.querySelector('.zoom').setAttribute('aria-label', '查看' + title + '原图');
  figure.querySelector('.zoom').onclick = () => showOriginal(i);
  grid.append(figure);
});
document.addEventListener('keydown', e => {
  if (e.altKey || e.ctrlKey || e.metaKey || e.shiftKey || e.isComposing) return;
  if (/^[123]$/.test(e.key)) return showOriginal(Number(e.key) - 1);
  if (dialog.open && e.target === viewport) return;
  const next = {ArrowLeft:phase-1, ArrowRight:phase+1, Home:0, End:stages.length-1}[e.key];
  if (next === undefined) return;
  e.preventDefault();
  seek(next);
});
$('#close').onclick = () => dialog.close();
dialog.onclick = e => { if (e.target === dialog) dialog.close(); };
render();
</script>
</body>
</html>
"""


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("renders", type=Path, help="由 miuix-desktop --bar-snapshots 生成的截图目录")
    parser.add_argument("--html", type=Path, required=True, help="输出 HTML 文件")
    parser.add_argument("--visibility", action="store_true", help="使用 --bar-visibility 采集的底栏显隐与样式切换图")
    args = parser.parse_args()
    try:
        stages = VISIBILITY if args.visibility else STAGES
        images = collect(args.renders, stages)
        page = PAGE.replace("__BARS__", json.dumps(BARS, ensure_ascii=False))
        page = page.replace("__STAGES__", json.dumps(stages, ensure_ascii=False))
        page = page.replace("__COUNT__", str(len(images)))
        page = page.replace("__MODE__", "visibility" if args.visibility else "paging")
        page = page.replace("__TITLE__", "底栏显隐与样式切换" if args.visibility else "底栏交互对照")
        page = page.replace("__DESCRIPTION__", (
            "依次隐藏、显示、切换再复原。每列标题按初始样式标注。"
            if args.visibility else "从 Home 点按第二项 Icon，再回到 Home。"
        ))
        args.html.parent.mkdir(parents=True, exist_ok=True)
        args.html.write_text(page.replace("__IMAGES__", json.dumps(images)), encoding="utf-8")
    except (OSError, ValueError) as error:
        parser.error(str(error))
    print(f"已嵌入 {len(images)} 张原始截图，保存至 {args.html}")


if __name__ == "__main__":
    main()
