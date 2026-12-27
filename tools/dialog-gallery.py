# SPDX-License-Identifier: GPL-3.0-only
"""Build an offline gallery of the six frames from each --dialog-snapshots run."""
import argparse
import base64
import itertools
import json
import struct
from pathlib import Path


# Physical PNG dimensions from desktop/src/routes/dialog_snapshots.rs.
SIZES = {"phone": (735, 1470), "landscape": (840, 480), "wide": (1024, 720)}
STAGES = ("enter", "mid", "open", "selected", "exit", "restored")


def collect(folder):
    images = {}
    for theme, view, case, stage in itertools.product(
        ("light", "dark"), SIZES, ("grouped", "long"), STAGES
    ):
        key = f"{theme}-{view}-{case}-{stage}"
        path = folder / f"{key}.png"
        data = path.read_bytes()
        if not data.startswith(b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR") or (
            data[16:24] != struct.pack(">II", *SIZES[view])
        ):
            width, height = SIZES[view]
            raise ValueError(f"Expected a {width} × {height} PNG: {path}")
        images[key] = "data:image/png;base64," + base64.b64encode(data).decode("ascii")
    return images


PAGE = """<!doctype html>
<html lang="zh-CN">
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<title>Miuix · 对话框交互回放</title>
<style>
* {box-sizing:border-box}
body {margin:0;background:#f4f5f7;color:#191b20;font:15px/1.5 MiSans,"Microsoft YaHei UI",sans-serif}
main {max-width:1312px;margin:auto;padding:26px 3vw}
header,nav,.group,.timeline {display:flex;align-items:center;justify-content:space-between;gap:12px;flex-wrap:wrap}
h1 {font-size:26px;margin:0}
small,p {font-size:14px;color:#606977}
p {margin:6px 0 18px}
.group {border-radius:14px;background:#e6e9ef;gap:2px;padding:4px}
button {padding:7px 13px;cursor:pointer;color:inherit;border:none;border-radius:11px;background:none;font:inherit}
button:hover {background:#ffffffa0}
button[aria-pressed=true] {color:#135cc3;background:white;box-shadow:0 1px 3px #23303c16}
:focus-visible {outline:3px solid #1766d9;outline-offset:2px}
.timeline {margin:15px 0 8px;justify-content:start}
#play {color:white;background:#1766d9;padding:9px 18px;min-width:98px}
#play:hover {background:#0c56bf}
#play:before {content:"";display:inline-block;border:6px solid transparent;border-left:10px solid currentColor;border-right:0;margin-right:8px}
#play[aria-pressed=true]:before {border:solid currentColor;border-width:0 3px;width:4px;height:12px}
#help {margin-left:auto}
#note {display:block;min-height:22px;margin-bottom:14px}
section {display:grid;grid-template-columns:repeat(2,minmax(0,1fr));gap:20px;justify-content:center;margin:auto}
section.single {grid-template-columns:minmax(0,1fr)}
figure {margin:0;text-align:center;min-width:0}
figcaption {margin-bottom:8px;font-weight:600}
.preview {display:block;width:100%;padding:0;cursor:zoom-in;border-radius:16px;box-shadow:0 2px 10px #1c2f4610}
.preview:hover {box-shadow:0 0 0 2px #2672e7}
.preview img {display:block;width:100%;height:auto;border-radius:inherit}
section[data-view=phone] {max-width:clamp(470px,calc(100vh - 300px),860px)}
section.single[data-view=phone] {max-width:clamp(225px,calc(50vh - 160px),420px)}
section.single[data-view=wide] {max-width:min(1024px, max(660px, calc((100vh - 284px) * 1.422)))}
section.single[data-view=landscape] {max-width:840px}
dialog {padding:0;border:0;border-radius:16px;max-width:96vw;max-height:94vh;color:inherit}
dialog::backdrop {background:#101621bb}
dialog header {padding:10px 16px;gap:4px}
dialog button {background:#edf0f5;padding:6px 12px}
#scroll {max-height:calc(94vh - 58px);overflow:auto;overscroll-behavior:contain}
#scroll img {display:block}
body:has(dialog[open]) {overflow:hidden}
@media (max-width:990px) {
  main {padding:18px 14px}
  h1 {font-size:22px}
  nav,.timeline {justify-content:start;gap:8px}
  .group {gap:0}
  button {padding:7px 10px}
  #help {margin-left:0}
}
@media (max-width:760px) {
  body,p,small {font-size:13px}
  section {gap:12px}
  section:not([data-view=phone]) {grid-template-columns:minmax(0,1fr)}
  .preview {border-radius:11px}
  button {padding:7px 8px}
  #play {padding:7px 12px;min-width:82px}
  #help {font-size:12px}
}
@media (max-width:540px) {
  .timeline {display:grid;grid-template-columns:auto 1fr}
  #phase {grid-area:2/1/3/-1}
  #help {justify-self:end}
  #phase button,#view button {padding:7px 5px}
  #view {width:100%}
}
@media (min-width:991px) and (max-height:800px) {
  main {padding-block:14px}
  p {margin-bottom:10px}
  .timeline {margin-top:9px}
  #note {margin-bottom:6px}
}
</style>
<main>
  <header><h1>Miuix · 对话框交互回放</h1><small id="size"></small></header>
  <p>72 张截图均由 Rust 版 GPU 离屏渲染，未使用上游原图或系统窗口截图。每组回放 6 张静帧，播放间隔与实际动画时长无关。</p>
  <nav aria-label="选择场景">
    <div class="group" id="view" role="group" aria-label="窗口尺寸">
      <button value="phone">手机 420 × 840</button><button value="landscape">横屏 840 × 480</button><button value="wide">大屏 1024 × 720</button>
    </div>
    <div class="group" id="case" role="group" aria-label="对话框类型">
      <button value="grouped">分组选项</button><button value="long">长列表</button>
    </div>
    <div class="group" id="theme" role="group" aria-label="主题">
      <button value="both">明暗对照</button><button value="light">浅色</button><button value="dark">深色</button>
    </div>
  </nav>
  <div class="timeline">
    <button id="play" aria-pressed="false">回放</button>
    <div class="group" id="phase" role="group" aria-label="交互阶段"></div>
    <small id="help">← → 切换阶段，点击截图查看原始尺寸</small>
  </div>
  <small id="note" aria-live="polite"></small>
  <section aria-label="对话框截图">
    <figure id="light"><figcaption>浅色</figcaption><button class="preview"><img></button></figure>
    <figure id="dark"><figcaption>深色</figcaption><button class="preview"><img></button></figure>
  </section>
</main>
<dialog aria-labelledby="title">
  <header><strong id="title"></strong><button id="close">关闭</button></header>
  <div id="scroll" tabindex="0" aria-label="原始尺寸截图"><img></div>
</dialog>
<script>
const images = __IMAGES__, sizes = __SIZES__, stages = __STAGES__;
const $ = selector => document.querySelector(selector);
const stageNames = ['入场','展开中','已展开','已选择','退出','已恢复'];
const state = {view:'phone', case:'grouped', theme:'both', phase:'open'};
const grid = $('section'), play = $('#play'), dialog = $('dialog');
let timer = null, paused = false;
for (const [index,key] of stages.entries()) {
  const b = document.createElement('button');
  b.value = key;
  b.textContent = stageNames[index];
  $('#phase').append(b);
}

function render() {
  const {view,case:kind,theme,phase} = state;
  for (const b of document.querySelectorAll('.group button')) {
    b.setAttribute('aria-pressed', b.value === state[b.parentNode.id]);
  }
  const [width,height] = sizes[view];
  $('#size').textContent = width + ' × ' + height + ' px　' + (view === 'phone' ? '1.75' : '1') + '×';
  $('#note').textContent = kind === 'grouped'
    ? 'Preferences 页面 · 选择 Date 和 Descending，点 Done 后保留两项选择。'
    : '独立长列表示例 · 点击禁用的 Album 02，再滚至末尾选择 Album 24 并点 Done。';
  grid.dataset.view = view;
  grid.classList.toggle('single', theme !== 'both');
  for (const figure of grid.children) {
    figure.hidden = theme !== 'both' && figure.id !== theme;
    if (figure.hidden) continue;
    const img = figure.querySelector('img');
    img.width = width;
    img.height = height;
    img.alt = [figure.firstElementChild.textContent, $('#case [aria-pressed=true]').textContent,
               stageNames[stages.indexOf(phase)]].join(' · ');
    img.src = images[[figure.id,view,kind,phase].join('-')];
  }
}

function stop(pause = false) {
  clearInterval(timer);
  timer = null;
  paused = pause;
  play.textContent = paused ? '继续' : '回放';
  play.setAttribute('aria-pressed', 'false');
}
play.onclick = () => {
  if (timer !== null) return stop(true);
  if (!paused) state.phase = stages[0];
  play.textContent = '暂停';
  play.setAttribute('aria-pressed','true');
  render();
  timer = setInterval(() => {
    state.phase = stages[stages.indexOf(state.phase) + 1];
    render();
    if (state.phase === stages[stages.length - 1]) stop();
  }, 900);
};
for (const b of document.querySelectorAll('.group button')) {
  b.onclick = () => {
    stop();
    state[b.parentNode.id] = b.value;
    render();
  };
}
document.addEventListener('keydown', event => {
  if (dialog.open || event.altKey || event.ctrlKey || event.metaKey) return;
  const step = event.key === 'ArrowLeft' ? -1 : event.key === 'ArrowRight' ? 1 : 0;
  if (!step) return;
  event.preventDefault();
  const next = $('#phase').children[stages.indexOf(state.phase) + step];
  if (next) {
    if ($('#phase').contains(document.activeElement)) next.focus();
    next.click();
  }
});

for (const b of document.querySelectorAll('.preview')) {
  b.onclick = event => {
    if (timer !== null) stop(true);
    const img = b.firstElementChild, rect = img.getBoundingClientRect();
    const x = event.detail ? (event.clientX - rect.left) / rect.width : .5;
    const y = event.detail ? (event.clientY - rect.top) / rect.height : .5;
    const viewport = $('#scroll');
    viewport.replaceChildren(img.cloneNode());
    $('#title').textContent = img.alt;
    dialog.showModal();
    viewport.scrollTo(x * sizes[state.view][0] - viewport.clientWidth / 2,
                      y * sizes[state.view][1] - viewport.clientHeight / 2);
  };
}
$('#close').onclick = () => dialog.close();
dialog.onclick = event => { if (event.target === dialog) dialog.close(); };
render();
</script>
</html>
"""


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("renders", type=Path, help="directory from --dialog-snapshots")
    parser.add_argument("--html", type=Path, required=True, help="standalone HTML output")
    args = parser.parse_args()
    try:
        images = collect(args.renders)
        html = PAGE.replace("__SIZES__", json.dumps(SIZES)).replace("__STAGES__", json.dumps(STAGES))
        args.html.parent.mkdir(parents=True, exist_ok=True)
        args.html.write_text(html.replace("__IMAGES__", json.dumps(images)), encoding="utf-8")
    except (OSError, ValueError) as error:
        parser.error(str(error))
    print(f"Embedded {len(images)} screenshots in {args.html}")


if __name__ == "__main__":
    main()
