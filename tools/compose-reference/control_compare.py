# SPDX-License-Identifier: GPL-3.0-only
"""Compare native control replay frames in the original physical pixel grid."""
import base64
from contextlib import contextmanager
from hashlib import sha256
from io import BytesIO
import json
from pathlib import Path
from tempfile import TemporaryDirectory

import numpy as np
from PIL import Image

SIZE = (720, 1563)


def _validate(compose, rust, regions):
    if not isinstance(regions, dict) or not regions:
        raise ValueError("Expected a nonempty mapping of PNG stems to control regions")
    for name, bounds in regions.items():
        if (not isinstance(name, str) or not name.strip() or name.lower().endswith(".png")
                or "/" in name or "\\" in name or "\0" in name):
            raise ValueError(f"Invalid PNG stem: {name!r}")
        if (not isinstance(bounds, list) or len(bounds) != 4 or any(type(n) is not int for n in bounds)
                or not (0 <= bounds[0] < bounds[2] <= SIZE[0] and 0 <= bounds[1] < bounds[3] <= SIZE[1])):
            raise ValueError(f"Invalid half-open region for {name}: {bounds!r}")
    expected = {name + ".png" for name in regions}
    for directory in (compose, rust):
        if not directory.is_dir():
            raise ValueError(f"Missing capture directory: {directory}")
        actual = {p.name for p in directory.iterdir() if p.name.lower().endswith(".png")}
        if actual != expected:
            raise ValueError(f"Missing or unexpected PNGs in {directory}: {sorted(actual ^ expected)}")
    if compose.samefile(rust):
        raise ValueError("Use separate reference and replay directories")


def read_frame(path, *, validate_only=False):
    try:
        data = path.read_bytes()
        # Pillow's verify stops before checking the final IEND checksum.
        if not data.endswith(b"\x00\x00\x00\x00IEND\xae\x42\x60\x82"):
            raise ValueError(f"Missing or invalid PNG end marker: {path}")
        stream = BytesIO(data)
        with Image.open(stream, formats=["PNG"]) as image:
            # Pillow also exposes 16-bit truecolor as RGB(A), dropping low bits.
            if (image.size != SIZE or image.mode not in ("RGB", "RGBA")
                    or data[24] != 8 or image.is_animated):
                raise ValueError(f"Expected a single 720x1563 8-bit RGB(A) PNG: {path}")
            image.verify()
            # verify() stops at the first IEND, possibly before its CRC.
            # A concatenated second PNG would pass the suffix test above.
            if stream.tell() < len(data) - 4:
                raise ValueError(f"Trailing data after PNG end marker: {path}")
        with Image.open(BytesIO(data), formats=["PNG"]) as image:
            if validate_only:
                # Still decode every scanline before publishing a recording.
                # Only comparisons need Pillow's full-frame NumPy export.
                image.load()
                return
            return np.asarray(image)[..., :3], data
    except (OSError, SyntaxError, Image.DecompressionBombError) as exc:
        raise ValueError(f"Invalid PNG: {path}") from exc


def _pair(compose, rust, name):
    left, right = (directory / (name + ".png") for directory in (compose, rust))
    if left.samefile(right):
        raise ValueError(f"Reference and replay refer to the same PNG: {name}")
    return read_frame(left), read_frame(right)


def _activity(a, b, start_a, start_b):
    """Compare signed RGB changes, preserving opposite moves and unchanged controls."""
    da = np.subtract(a, start_a, dtype=np.int16)
    db = np.subtract(b, start_b, dtype=np.int16)

    def changed(diff):
        return int(np.count_nonzero(diff[..., 0] | diff[..., 1] | diff[..., 2]))

    changed_a, changed_b = changed(da), changed(db)
    np.subtract(da, db, out=da)
    np.abs(da, out=da)
    return {"composeChangedPixels": changed_a, "rustChangedPixels": changed_b,
            "mae": float(da.mean()), "maxDelta": int(da.max())}


def _measure(name, bounds, a, b, readings):
    """Release the full-frame delta and peak before activity or the next decode."""
    delta = np.subtract(a, b, dtype=np.int16)
    np.abs(delta, out=delta)
    peak = np.maximum(delta[..., 0], delta[..., 1])
    np.maximum(peak, delta[..., 2], out=peak)
    # Controls have no static tile panel. The largest possible sum is
    # 720 * 1563 * 3 * 255, exactly representable in the float64 mean.
    count = int(np.count_nonzero(peak))
    row, col = divmod(int(peak.argmax()), peak.shape[1])
    x, y, right, bottom = bounds
    local = peak[y:bottom, x:right]
    item = {
        "name": name, "mae": float(delta.mean()), "region": bounds.copy(),
        "regionMae": float(delta[y:bottom, x:right].mean()),
        "changedPixels": count, "maxDelta": int(peak[row, col]),
        "maxAt": [col, row] if count else None,
        "regionChangedPixels": int(np.count_nonzero(local)),
        "regionMaxDelta": int(local.max()),
    }
    if readings and name in readings:
        # Keep the established wheel crop and measure the readout
        # independently in the same unmodified physical-pixel pair.
        value = readings[name]
        x0, y0, x1, y1 = value["region"]
        area = peak[y0:y1, x0:x1]
        item["pickerValue"] = dict(value, mae=float(delta[y0:y1, x0:x1].mean()),
                                   changedPixels=int(np.count_nonzero(area)),
                                   maxDelta=int(area.max()))
    return item


def evaluate(compose: Path, rust: Path, regions: dict[str, list[int]], html: Path | None = None,
             *, readings: dict | None = None) -> dict:
    """Compare RGB bytes without alpha compositing, registration, resizing or masking."""
    _validate(compose, rust, regions)
    items = []
    pairs, sources = {}, {"a": {}, "b": {}}
    idle = None
    with _report(html) as output:
        for name, bounds in regions.items():
            (a, raw_a), (b, raw_b) = _pair(compose, rust, name)
            item = _measure(name, bounds, a, b, readings)
            # Replay stages have an alphanumeric suffix. Cache one scene
            # only, and also support unordered or partial frame mappings.
            scene, sep, stage = name.rpartition("-")
            anchor = scene + "-idle"
            if sep and stage == "idle":
                idle = (name, a, b)
            elif sep and anchor in regions:
                if idle is None or idle[0] != anchor:
                    idle = (anchor, *(rgb for rgb, _ in _pair(compose, rust, anchor)))
                x, y, right, bottom = bounds
                area = np.s_[y:bottom, x:right]
                item["regionFromIdle"] = _activity(a[area], b[area], idle[1][area], idle[2][area])
            if output:
                _write_row(output, item, len(items), (raw_a, raw_b), pairs, sources)
            items.append(item)
            # Assignment to a new pair would keep the old one live during decode.
            del a, b, raw_a, raw_b
    return {"size": list(SIZE), "items": items}


def _write_row(output, item, index, images, pairs, sources):
    # Keep the scores per frame. An entire duplicate pair refers to its
    # first row. A duplicate side points directly to its original data URL.
    if index:
        output.write(",\n")
    key = tuple(sha256(raw).digest() for raw in images)
    first = pairs.setdefault(key, index)
    if first != index:
        output.write(json.dumps({**item, "imagesAt": first}).replace("<", "\\u003c"))
        return
    # Stream only one base64 payload at a time. Its alphabet needs no
    # JSON or HTML escaping, unlike the frame name and other metadata.
    output.write(json.dumps(item).replace("<", "\\u003c")[:-1])
    for side, digest, raw in zip(("a", "b"), key, images, strict=True):
        source = sources[side].setdefault(digest, index)
        output.write(f', "{side}": ')
        if source == index:
            output.write('"data:image/png;base64,')
            output.write(base64.b64encode(raw).decode("ascii"))
            output.write('"')
        else:
            output.write(str(source))
    output.write("}")


@contextmanager
def _report(path):
    # Stream one pair at a time. A corrupt late frame must not replace a valid report.
    if path is None:
        yield None
        return
    if path.suffix.lower() == ".png":
        raise ValueError("HTML output cannot replace a PNG")
    path.parent.mkdir(parents=True, exist_ok=True)
    with TemporaryDirectory(dir=path.parent) as folder:
        temp = Path(folder) / "controls.html"
        prefix, suffix = _VIEWER.split("__ITEMS__")
        with temp.open("w", encoding="utf-8") as output:
            output.write(prefix)
            yield output
            output.write(suffix)
        temp.replace(path)


_VIEWER = """<!doctype html>
<html lang="zh-CN"><head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width,initial-scale=1">
<title>Miuix · 控件回放对照</title>
<style>
:root{color-scheme:light;--bg:#f5f6fa;--surface:white;--ink:#181e29;--muted:#596376;--line:#dae0ea;
  --accent:#1452b8;--accent-bg:#eaf1ff;font:15px/1.55 MiSans,system-ui,sans-serif}
:root[data-theme=dark]{color-scheme:dark;--bg:#101114;--surface:#1c1e23;--ink:#f5f6fa;--muted:#b5bdcd;
  --line:#3c414d;--accent:#a3c6ff;--accent-bg:#1d355a}
*{box-sizing:border-box}
[hidden]{display:none!important}
body{margin:0;background:var(--bg);color:var(--ink);font-variant-numeric:tabular-nums}
main{max-width:1080px;margin:auto;padding:24px 18px}
header,.line{display:flex;align-items:center;flex-wrap:wrap;gap:8px 14px}
header{justify-content:space-between;margin-bottom:16px}
h1{font-size:clamp(22px,4vw,28px);margin:0}
p,figcaption,small{font-size:14px;color:var(--muted);margin:0}
.panel{background:var(--surface);border-radius:20px;padding:18px}
.filters{display:grid;grid-template-columns:1fr 2fr 1.25fr;gap:12px}
.filters label{font-size:14px;color:var(--muted);min-width:0}
select,button{font:inherit;background:var(--surface);color:var(--ink);border:1px solid var(--line);
  padding:6px 12px;border-radius:10px;min-height:40px;cursor:pointer}
select{font-size:15px;width:100%;display:block;margin-top:4px}
button:disabled,input:disabled{opacity:.45;cursor:default}
button:enabled:hover,select:hover{border-color:var(--accent)}
button[aria-pressed=true]{background:var(--accent-bg);border-color:var(--accent);color:var(--accent);font-weight:600}
:focus-visible{outline:3px solid var(--accent);outline-offset:3px}
input{accent-color:var(--accent);cursor:pointer}
input[type=range]{flex:1;min-width:48px;margin:0;height:36px}
input[type=checkbox]{width:18px;height:18px;margin:0}
.timeline{margin:16px 0;flex-wrap:nowrap}
#index{min-width:5ch;text-align:center;color:var(--muted)}
.toolbar{border-top:1px solid var(--line);padding-top:14px;justify-content:space-between}
.modes{gap:5px}
#blend{margin-top:10px}
#screens{display:grid;gap:16px;margin:16px 0 10px;padding:4px 0;outline-offset:5px}
#screens.pair{grid-template-columns:repeat(2,minmax(0,1fr))}
figure{margin:0;min-width:0;text-align:center}
figcaption{font-weight:600;margin-bottom:8px}
svg{display:block;margin:auto;overflow:hidden;outline:1px solid var(--line);
  width:min(100%,var(--cap));height:auto;aspect-ratio:var(--ratio)}
#hint{text-align:center;font-size:13px}
table{width:100%;border-spacing:0;margin:14px 0 8px;text-align:right}
th,td{padding:8px}
th:first-child{text-align:left}
thead{color:var(--muted);font-size:14px}
tbody tr[aria-current=true]{color:var(--accent);background:var(--accent-bg)}
#source,#status{overflow-wrap:anywhere}
details{margin-top:14px;color:var(--muted);font-size:14px}
summary{cursor:pointer;font-weight:600}
details p{margin-top:6px}
@media(max-width:610px){
  main{padding:14px 10px}.panel{padding:12px}.filters{grid-template-columns:1fr 1.35fr}
  .filters label:last-child{grid-column:1/-1}
  button,select{padding:6px 9px}.timeline{gap:6px}.timeline button{font-size:14px}
  #screens{gap:8px}th,td{padding:7px 3px;font-size:13px}
}
</style></head>
<body><main>
<header><h1>控件回放对照</h1><p id="count"></p></header>
<section class="panel" aria-label="选择回放与预览">
<div class="filters">
  <label>主题<select id="theme"></select></label>
  <label>场景<select id="scene"></select></label>
  <label>阶段<select id="stage"></select></label>
</div>
<div class="line timeline">
  <button id="prev">上一阶段</button>
  <input type="range" id="seek" min="0" step="1" aria-label="当前场景的回放阶段">
  <output id="index" for="seek"></output><button id="next">下一阶段</button>
</div>
<div class="line toolbar">
  <div class="line modes" role="group" aria-label="对照方式">
    <button data-mode="pair">并排</button><button data-mode="overlay">叠图</button>
    <button data-mode="compose">Compose</button><button data-mode="rust">Rust</button>
  </div>
  <label class="line"><input type="checkbox" id="crop" checked>只看控件区域</label>
</div>
<div id="blend" class="line" hidden><label for="mix">Rust 不透明度</label>
  <input type="range" id="mix" min="0" max="100" value="50" step="1"><output id="ratio" for="mix"></output>
</div>
<div id="screens" tabindex="0" role="group" aria-label="截图对照" aria-describedby="hint">
  <figure><figcaption id="caption">Compose</figcaption>
    <svg id="view" role="img" aria-labelledby="caption" xmlns="http://www.w3.org/2000/svg">
      <image id="a" width="720" height="1563"/></svg></figure>
  <figure id="second"><figcaption id="rustCaption">Rust</figcaption>
    <svg id="viewB" role="img" aria-labelledby="rustCaption" xmlns="http://www.w3.org/2000/svg">
      <image id="b" width="720" height="1563"/></svg></figure>
</div>
<p id="hint">聚焦预览后，可用 ← 和 → 切换阶段，Home 和 End 跳到首尾，数字 1 至 4 选择对照方式。</p>
</section>
<table aria-label="原图 RGB 差异">
  <thead><tr><th scope="col">范围</th><th scope="col">平均误差</th><th scope="col">差异像素</th><th scope="col">最大偏差</th></tr></thead>
  <tbody>
    <tr id="local"><th scope="row">控件区域</th><td id="localMae"></td><td id="localCount"></td><td id="localPeak"></td></tr>
    <tr id="full"><th scope="row">全图</th><td id="fullMae"></td><td id="fullCount"></td><td id="fullPeak"></td></tr>
  </tbody>
</table>
<p id="status" role="status" aria-atomic="true"></p>
<p id="activity" hidden></p><p id="bounds"></p><p id="source"></p>
<details><summary>如何读数</summary>
<p>滑杆每一步对应一组截图，相邻阶段的时间间隔可能不同。切换场景或主题时，优先保留当前阶段。</p>
<p>平均误差是每个 RGB 通道绝对差值的平均数，最大偏差取其中的最大值，范围为 0 到 255。
任一通道不同即计为一个差异像素。统计使用 720 × 1563 原图，忽略透明度，预览缩放和叠图比例不影响结果。</p>
<p>有初始截图时，还可比较控件区域的变化。各端分别与自己的初始截图相减，再比较两端的通道增减量。
变化偏差最大可达 510。变化像素为零仅表示选区画面未变。</p>
<p>坐标从原图左上角开始。控件区域包含左边和上边，不含右边和下边。</p>
</details>
</main>
<script>
const items=[__ITEMS__];
const $=id=>document.getElementById(id);
const labels=new Map([
  ["switch","开关"],["checkbox","复选框"],["search","搜索"],["tabs","标签页"],["menu","菜单"],
  ["badge","导航角标"],["floating","悬浮与停靠切换"],["visibility","底栏显隐"],
  ["slider","滑块"],["range","范围滑块"],["picker","数字选择器"],["picker-drag","数字选择器拖动"],
  ["dialog","对话框"],["glass-dialog","玻璃对话框"],["sheet","底部面板"],["glass-sheet","玻璃底部面板"],
  ["sheet-dismiss","底部面板下拉关闭"],["half-sheet-rebound","半屏面板回弹"],
  ["half-sheet-fling","半屏面板快速下拉"],["glass-sheet-reverse","玻璃面板反向拖动"],
  ["half-sheet","半屏面板"],["segment","分段控件"],["popup","弹出菜单"],["dropdown","下拉菜单"],
  ["glass-nav","玻璃导航栏"],["glass-action","玻璃操作栏"],["glass-search","玻璃搜索"],
  ["sheet-field","面板输入框"],["half-sheet-field","半屏玻璃输入框"],["search-clear","搜索输入与清除"],
  ["action","玻璃底栏"]
]);
const phases=new Map([
  ["before","操作前"],
  ["navigation","导航栏"],["closing","导航栏退出"],["entering","操作栏进入"],["idle","初始"],
  ["pressing","开始按压"],["pressed","按住"],["drag","拖动"],["release","松开"],
  ["early","变化初期"],["middle","变化中段"],["settled","稳定"],["reselected","再次选择"],
  ["typing","提交文字"],["floating","标签过渡"],["filled","输入完成"],
  ["cleardown","按下清除"],["deleting","清除中"],["cleared","已清空"],
  ["grip","按住拖动条"],["turn","转向"],["spring","松开初期"],["motion","动画中段"],["result","最终状态"],
  ["leaving","退出中"],["handoff","切回按钮"],["rebound","按钮回弹"],["recenter","按钮回位中"],
  ["restored","恢复"],["after","操作后"],["","单张截图"]
]);
const themes=new Map(),themeNames=new Map([["light","浅色"],["dark","深色"],["other","未标注"]]);
// Only the final hyphen separates a phase from a potentially multiword scene.
let pickerTotal=0,pickerMatches=0;
for(const row of items){
  if(row.pickerValue?.rust!==undefined){
    pickerTotal++;
    if(row.pickerValue.match)pickerMatches++;
  }
  const name=row.name,theme=name.startsWith("light-")?"light":name.startsWith("dark-")?"dark":"other";
  const stem=theme==="other"?name:name.slice(theme.length+1);
  const last=stem.lastIndexOf("-"),split=last>0&&last<stem.length-1;
  const scene=split?stem.slice(0,last):stem||name,phase=split?stem.slice(last+1):"";
  if(!themes.has(theme))themes.set(theme,new Map());
  const group=themes.get(theme);
  if(!group.has(scene))group.set(scene,[]);
  group.get(scene).push({phase,row});
}
// evaluate() accepts partial, unordered mappings. Retain capture order when
// a future phase cannot be placed reliably in the known timeline.
const normalOrder=[...phases.keys()];
// Dragging a sheet is the second gesture, after the panel has opened.
const sheetOrder="idle pressed early middle settled grip turn drag release spring motion result".split(" ");
const sheetDrags=new Set(["sheet-dismiss","half-sheet-rebound","half-sheet-fling","glass-sheet-reverse"]);
for(const scenes of themes.values()){
  for(const [scene,group] of scenes){
    const order=sheetDrags.has(scene)?sheetOrder:normalOrder;
    if(group.every(f=>order.includes(f.phase)))group.sort((a,b)=>order.indexOf(a.phase)-order.indexOf(b.phase));
  }
}
const modes=Array.from(document.querySelectorAll("[data-mode]"));
let frames,current,mode="pair";
function choose(id,keys,names){
  const select=$(id),prior=select.value;
  select.replaceChildren();
  for(const key of keys)select.add(new Option(names.get(key)??key,key));
  select.selectedIndex=Math.max(0,keys.indexOf(prior));
}
function changeTheme(){
  const theme=$("theme").value;
  document.documentElement.dataset.theme=theme;
  const scenes=themes.get(theme);
  choose("scene",[...scenes.keys()],labels);
  const count=[...scenes.values()].reduce((sum,group)=>sum+group.length,0);
  $("count").textContent=themeNames.get(theme)+" · "+scenes.size+" 个场景 · "+count+" 组截图"+
    (pickerTotal?" · 全部场景读数匹配 "+pickerMatches+" / "+pickerTotal:"");
  changeScene();
}
function changeScene(){
  frames=themes.get($("theme").value).get($("scene").value);
  choose("stage",frames.map(f=>f.phase),phases);
  $("seek").max=frames.length-1;
  $("seek").disabled=frames.length===1;
  show($("stage").selectedIndex);
}
// Keep the original row identity instead of comparing long data URLs.
// A hidden side catches up when the comparison mode changes.
const displayed={};
function showImages(){
  const pair=current.imagesAt===undefined?current:items[current.imagesAt];
  for(const id of ["a","b"]){
    if(mode===(id==="a"?"rust":"compose"))continue;
    const source=typeof pair[id]==="number"?items[pair[id]]:pair;
    if(displayed[id]===source)continue;
    $(id).setAttribute("href",source[id]);
    displayed[id]=source;
  }
}
function show(n){
  const i=Math.max(0,Math.min(frames.length-1,n)),{row,phase}=frames[i];
  $("stage").selectedIndex=i;
  $("seek").value=i;
  $("index").textContent=(i+1)+" / "+frames.length;
  $("seek").setAttribute("aria-valuetext",$("index").textContent+" · "+(phases.get(phase)??phase));
  $("prev").disabled=i===0;
  $("next").disabled=i===frames.length-1;
  if(current!==row){
    current=row;
    showImages();
    score("local",row.regionMae,row.regionChangedPixels,row.regionMaxDelta);
    score("full",row.mae,row.changedPixels,row.maxDelta);
    const motion=row.regionFromIdle;
    $("activity").hidden=!motion;
    if(motion){
      $("activity").textContent="控件区域相对初始截图，Compose 变化 "+motion.composeChangedPixels.toLocaleString("zh-CN")+
        " 像素，Rust 变化 "+motion.rustChangedPixels.toLocaleString("zh-CN")+" 像素。"+
        "两端变化的平均误差 "+motion.mae.toFixed(4)+"，最大偏差 "+motion.maxDelta+"。";
    }
    const value=row.pickerValue;
    $("source").textContent="文件名　"+row.name+".png"+(value?
      "　Compose 选中值 "+value.compose+
      (value.rust===undefined?"":"　Rust 选中值 "+value.rust+(value.match?"（一致）":"（不一致）"))+
      "　读数区域平均误差 "+value.mae.toFixed(4)+
      "　差异像素 "+value.changedPixels.toLocaleString("zh-CN"):"");
  }
  crop();
}
function score(id,mae,count,peak){
  $(id+"Mae").textContent=mae.toFixed(4);
  $(id+"Count").textContent=count.toLocaleString("zh-CN");
  $(id+"Peak").textContent=peak;
}
function crop(){
  const local=$("crop").checked,[x,y,r,b]=current.region;
  const box=local?[x,y,r-x,b-y]:[0,0,720,1563];
  for(const id of ["view","viewB"])$(id).setAttribute("viewBox",box.join(" "));
  $("screens").style.setProperty("--ratio",box[2]+"/"+box[3]);
  $("screens").style.setProperty("--cap",(60*box[2]/box[3])+"vh");
  $("local").setAttribute("aria-current",String(local));
  $("full").setAttribute("aria-current",String(!local));
  const phase=frames[$("stage").selectedIndex].phase,scene=$("scene").value;
  $("status").textContent=(labels.get(scene)??scene)+" · "+(phases.get(phase)??phase)+"　"+
    (local?"控件区域":"全图")+"平均误差 "+(local?current.regionMae:current.mae).toFixed(4);
  $("bounds").textContent="控件区域 "+(r-x)+" × "+(b-y)+" px，左上角 ("+x+", "+y+")，右下角 ("+r+", "+b+")。"+
    (current.maxAt?"全图最大偏差位于 ("+current.maxAt.join(", ")+")。":"全图 RGB 一致。");
}
function blend(){
  const mix=Number($("mix").value);
  $("ratio").textContent=mix+"%";
  $("mix").setAttribute("aria-valuetext",mix+"%");
  $("a").style.opacity=mode==="rust"||(mode==="overlay"&&mix===100)?0:1;
  $("b").style.opacity=mode==="overlay"?mix/100:mode==="compose"?0:1;
}
function compare(next){
  mode=next;
  for(const button of modes)button.setAttribute("aria-pressed",String(button.dataset.mode===mode));
  const pair=mode==="pair";
  $("screens").classList.toggle("pair",pair);
  $("second").hidden=!pair;
  $("blend").hidden=mode!=="overlay";
  $("caption").textContent=mode==="rust"?"Rust":mode==="overlay"?"Compose 与 Rust 叠图":"Compose";
  // Reuse the two original images. Changing opacity never reloads either PNG.
  const parent=pair?$("viewB"):$("view");
  if($("b").parentNode!==parent)parent.append($("b"));
  showImages();
  blend();
}
$("theme").onchange=changeTheme;
$("scene").onchange=changeScene;
$("stage").onchange=()=>show($("stage").selectedIndex);
$("seek").oninput=()=>show(Number($("seek").value));
$("prev").onclick=()=>show($("stage").selectedIndex-1);
$("next").onclick=()=>show($("stage").selectedIndex+1);
$("crop").onchange=crop;
$("mix").oninput=blend;
for(const button of modes)button.onclick=()=>compare(button.dataset.mode);
$("screens").onkeydown=event=>{
  if(event.altKey||event.ctrlKey||event.metaKey||event.isComposing)return;
  const i=$("stage").selectedIndex;
  switch(event.key){
    case "ArrowLeft":show(i-1);break;
    case "ArrowRight":show(i+1);break;
    case "Home":show(0);break;
    case "End":show(frames.length-1);break;
    case "1":case "2":case "3":case "4":compare(modes[Number(event.key)-1].dataset.mode);break;
    default:return;
  }
  event.preventDefault();
};
choose("theme",[...themes.keys()],themeNames);
changeTheme();
compare("pair");
</script></body></html>
"""
