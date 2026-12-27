# SPDX-License-Identifier: GPL-3.0-only
"""Build a self-contained Chinese gallery from miuix-desktop --menu-snapshots."""
import argparse
import base64
import json
import struct
from pathlib import Path


def collect(folder):
    # Keep the capture matrix in sync with desktop/src/routes/menu_snapshots.rs.
    images = {}
    for kind in ("icon", "cascading"):
        for phase in ("enter", "primary", "morph", "secondary", "exit", "restored"):
            if kind == "icon" and phase not in ("enter", "primary", "exit"):
                continue
            for theme in ("light", "dark"):
                for host in ("overlay", "window"):
                    if phase == "restored" and host != "window":
                        continue
                    name = f"{theme}-{host}-{kind}-{phase}"
                    path = folder / f"{name}.png"
                    data = path.read_bytes()
                    if not data.startswith(b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR") or (
                        data[16:24] != struct.pack(">II", 735, 1470)
                    ):
                        raise ValueError(f"Expected a 735 × 1470 PNG: {path}")
                    images[name] = "data:image/png;base64," + base64.b64encode(data).decode("ascii")
    return images


PAGE = """<!doctype html>
<html lang="zh-CN">
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<title>Miuix · 菜单交互对照</title>
<style>
* {box-sizing:border-box}
body {margin:0;background:#f4f5f7;color:#191b20;font:15px/1.5 MiSans,"Microsoft YaHei UI",sans-serif}
main {max-width:1440px;margin:auto;padding:26px 3vw}
header,nav,.group,dialog header {display:flex;align-items:center;flex-wrap:wrap;gap:10px;justify-content:space-between}
h1 {font-size:26px;margin:0}
small,p {color:#626a78;font-size:14px}
p {margin:6px 0 20px}
.group {background:#e6e9ef;border-radius:14px;gap:2px;padding:4px;justify-content:start}
button {font:inherit;color:inherit;border:none;border-radius:11px;padding:7px 14px;cursor:pointer;background:transparent}
button:hover {background:#ffffffaa}
button[aria-pressed=true] {background:white;font-weight:600;color:#135cc3;box-shadow:0 1px 3px #23303c16}
#kind button[aria-pressed=true] {background:#1766d9;color:white}
:focus-visible {outline:3px solid #1766d9;outline-offset:2px}
#tip {margin:14px 0 10px;display:block}
section {display:grid;grid-template-columns:repeat(4,minmax(0,1fr));gap:18px;justify-content:center}
section.pair {grid-template-columns:repeat(2,minmax(0,1fr));max-width:calc(50% - 9px);margin:auto}
figure {margin:0;text-align:center}
figcaption {margin-bottom:9px;font-weight:600}
.preview {display:block;width:100%;padding:0;cursor:zoom-in;border-radius:16px;box-shadow:0 2px 10px #1c2f460c}
.preview img {display:block;width:100%;border-radius:inherit;height:auto}
.preview:hover {box-shadow:0 0 0 2px #2672e7}
dialog {border:0;padding:0;border-radius:16px;width:fit-content;max-width:96vw;max-height:94vh;color:inherit}
dialog::backdrop {background:#101621bb}
dialog header {padding:10px 16px;gap:4px}
dialog button {padding:6px 12px;background:#edf0f5}
#scroll {max-height:calc(94vh - 58px);overflow:auto;overscroll-behavior:contain}
#scroll img {display:block}
body:has(dialog[open]) {overflow:hidden}
@media (min-width:1010px) {
  main {width:clamp(900px,calc(200vh - 470px + 6vw),100%)}
}
@media (max-width:900px) {
  main {padding:18px 14px}
  section,section.pair {grid-template-columns:repeat(2,minmax(0,1fr));max-width:none;gap:14px}
  button {padding:7px 10px}
  h1 {font-size:22px}
}
@media (max-width:540px) {
  body,small,p {font-size:13px}
  button {padding:7px}
  #phase {gap:0}
  #phase button {padding:7px 6px}
  .preview {border-radius:10px}
}
</style>
<main>
  <header><h1>Miuix · 菜单交互对照</h1><small>34 张 PNG　735 × 1470　1.75×</small></header>
  <p>所有画面均为 Rust 离屏渲染的交互截图。Window 场景验证弹窗请求，未截取系统原生窗口，也未使用上游原图。</p>
  <nav aria-label="截图筛选">
    <div class="group" id="kind" role="group" aria-label="菜单类型">
      <button value="icon">普通菜单</button><button value="cascading">级联菜单</button>
    </div>
    <div class="group" id="phase" role="group" aria-label="交互阶段">
      <button value="enter">入场</button><button value="primary">一级菜单</button>
      <button value="morph">转场</button><button value="secondary">二级菜单</button>
      <button value="exit">退出</button><button value="restored">恢复</button>
    </div>
  </nav>
  <small id="tip" aria-live="polite"></small>
  <section aria-label="截图对照"></section>
</main>
<dialog aria-labelledby="title">
  <header><strong id="title"></strong><button id="close">关闭</button></header>
  <div id="scroll" tabindex="0" aria-label="原始尺寸截图"><img width="735" height="1470" alt=""></div>
</dialog>
<script>
const images = __IMAGES__;
const $ = selector => document.querySelector(selector);
const types = [...document.querySelectorAll('#kind button')];
const phases = [...document.querySelectorAll('#phase button')];
const dialog = $('dialog'), grid = $('section');
let kind = types[0], phase = phases[1];

function render() {
  for (const b of types) b.setAttribute('aria-pressed', b === kind);
  for (const b of phases) b.hidden = !images['light-window-' + kind.value + '-' + b.value];
  if (phase.hidden) phase = phases[1];
  for (const b of phases) b.setAttribute('aria-pressed', b === phase);
  const restored = phase.value === 'restored';
  $('#tip').textContent = (restored ? '仅 Window 级联菜单采集了恢复帧。' : '') +
    '用 ← → 切换阶段，点击截图查看原始尺寸。';
  grid.classList.toggle('pair', restored);
  grid.replaceChildren();
  for (const [theme, label] of [['light','浅色'], ['dark','深色']]) {
    for (const host of ['Overlay','Window']) {
      const name = [theme, host.toLowerCase(), kind.value, phase.value].join('-');
      if (!images[name]) continue;
      const caption = label + ' · ' + host;
      const figure = document.createElement('figure');
      figure.innerHTML = '<figcaption></figcaption><button class="preview"><img width="735" height="1470"></button>';
      figure.firstChild.textContent = caption;
      const image = figure.querySelector('img');
      image.alt = caption + ' · ' + kind.textContent + ' · ' + phase.textContent;
      image.src = images[name];
      figure.querySelector('button').onclick = event => {
        const bounds = image.getBoundingClientRect();
        const x = event.detail ? (event.clientX - bounds.left) / bounds.width : .5;
        const y = event.detail ? (event.clientY - bounds.top) / bounds.height : .5;
        $('#title').textContent = image.alt;
        const full = $('#scroll img');
        full.src = image.src;
        full.alt = image.alt;
        dialog.showModal();
        const viewport = $('#scroll');
        viewport.scrollTo(x * full.width - viewport.clientWidth / 2,
                          y * full.height - viewport.clientHeight / 2);
      };
      grid.append(figure);
    }
  }
}
for (const b of types) b.onclick = () => { kind = b; render(); };
for (const b of phases) b.onclick = () => { phase = b; render(); };
document.addEventListener('keydown', event => {
  if (dialog.open || event.altKey || event.ctrlKey || event.metaKey) return;
  const step = event.key === 'ArrowLeft' ? -1 : event.key === 'ArrowRight' ? 1 : 0;
  if (!step) return;
  event.preventDefault();
  const available = phases.filter(b => !b.hidden);
  const next = available[available.indexOf(phase) + step];
  if (next) {
    if (phases.includes(document.activeElement)) next.focus();
    next.click();
  }
});
$('#close').onclick = () => dialog.close();
dialog.onclick = event => { if (event.target === dialog) dialog.close(); };
render();
</script>
</html>
"""


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("renders", type=Path, help="directory produced by --menu-snapshots")
    parser.add_argument("--html", type=Path, required=True, help="standalone HTML output")
    args = parser.parse_args()
    try:
        images = collect(args.renders)
        args.html.parent.mkdir(parents=True, exist_ok=True)
        args.html.write_text(PAGE.replace("__IMAGES__", json.dumps(images)), encoding="utf-8")
    except (OSError, ValueError) as error:
        parser.error(str(error))
    print(f"Embedded {len(images)} screenshots in {args.html}")


if __name__ == "__main__":
    main()
