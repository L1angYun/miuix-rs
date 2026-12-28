# SPDX-License-Identifier: GPL-3.0-only
"""Localize static RGB differences without resampling or modifying either image."""
import numpy as np

# Bound report size independently of the viewport. These control the inspection
# grid and the number of previews, not the interpretation of a comparison.
GRID = 12
PREVIEWS = 5


def _bounds(values, x, y):
    """Smallest half-open rectangle containing nonzero pixels, in image coordinates."""
    rows = np.flatnonzero(values.any(axis=1))
    if not rows.size:
        return None
    cols = np.flatnonzero(values.any(axis=0))
    return [x + int(cols[0]), y + int(rows[0]), x + int(cols[-1]) + 1, y + int(rows[-1]) + 1]


def _stats(diff, peak, over, x=0, y=0):
    # Each pixel contributes at most once to a count, regardless of how
    # many channels differ. argmax breaks ties in row-major order.
    count = int(np.count_nonzero(peak))
    high = int(np.count_nonzero(over))
    row, col = divmod(int(peak.argmax()), peak.shape[1])
    return {
        "changedPixels": count,
        "changedPercent": 100 * (count / peak.size),
        "over16Pixels": high,
        "percent": 100 * (high / peak.size),
        "changedBounds": _bounds(peak, x, y),
        "over16Bounds": _bounds(over, x, y),
        "maxDelta": int(peak[row, col]),
        "maxAt": [x + col, y + row] if count else None,
        "maxRGB": diff[row, col].tolist() if count else None,
    }


def locate(diff, peak, over):
    """Return the exact global MAE plus the worst tiles and the peak's tile.

    Tiles partition the actual image without gaps or padding. Their RGB sums
    also produce the whole-image mean, weighted by the actual pixel counts.
    """
    h, w = peak.shape
    longest = max(w, h)
    divisions = min(GRID, longest)
    cols = max(1, round(divisions * w / longest))
    rows = max(1, round(divisions * h / longest))
    xs = [i * w // cols for i in range(cols + 1)]
    ys = [j * h // rows for j in range(rows + 1)]
    result = _stats(diff, peak, over)
    result.update(grid=[cols, rows], regions=[])
    if result["maxAt"] is None:
        return 0., result
    px, py = result["maxAt"]
    total, tiles = 0, []
    for y, bottom in zip(ys, ys[1:]):
        for x, right in zip(xs, xs[1:]):
            block = diff[y:bottom, x:right]
            error = int(block.sum(dtype=np.int64))
            total += error
            if error:
                tiles.append((error / block.size, [x, y, right, bottom]))
    # Stable sort keeps spatial order for ties. A single extreme pixel can
    # fall outside the first few tiles by mean error, so always include it.
    tiles.sort(key=lambda t: -t[0])
    for rank, (mae, bounds) in enumerate(tiles):
        x, y, right, bottom = bounds
        if rank >= PREVIEWS and not (x <= px < right and y <= py < bottom):
            continue
        rect = np.s_[y:bottom, x:right]
        local = _stats(diff[rect], peak[rect], over[rect], x, y)
        result["regions"].append(dict(bounds=bounds, mae=mae, **local))
    return total / diff.size, result


def with_region_panel(template):
    """Add static-only inspection controls before embedding the large PNG payload."""
    return template.replace("</html>", PANEL + "\n</html>", 1)


PANEL = r"""
<script>
(() => {
  if (!payload.items.some(item => item.difference)) return;
  const panel=document.createElement("details");
  panel.id="differences";
  panel.innerHTML=`
    <summary>差异定位　<span id="delta-summary"></span></summary>
    <p id="delta-bounds"></p>
    <div id="delta-tiles">
      <label>查看局部　<select id="delta-choice" style="max-width:100%"></select></label>
      <p id="delta-stats" aria-live="polite"></p>
      <p id="delta-local-bounds"></p>
      <div style="display:grid;grid-template-columns:repeat(2,minmax(0,1fr));gap:10px">
        <figure><figcaption>Compose 局部</figcaption><canvas id="delta-a"></canvas></figure>
        <figure><figcaption>Rust 局部</figcaption><canvas id="delta-b"></canvas></figure>
      </div>
    </div>
    <p id="delta-method"></p>`;
  $("scores").after(panel);
  const select=$("delta-choice");
  const bounds=b=>b?"x "+b[0]+"–"+(b[2]-1)+"，y "+b[1]+"–"+(b[3]-1):"无";
  const peak=d=>d.maxAt?"最大偏差 "+d.maxDelta+"，坐标 ("+d.maxAt.join(", ")+")，RGB 绝对差 ("+d.maxRGB.join(", ")+")":"无差异";
  let current,lastActive;
  function preview(){
    if (!panel.open || !current?.difference || !active) return;
    const r=current.difference.regions[select.selectedIndex];
    if (!r) return;
    const [x,y,right,bottom]=r.bounds, w=right-x, h=bottom-y;
    $("delta-stats").textContent=w+" × "+h+" px　·　局部平均误差 "+r.mae.toFixed(3)+
      "　·　差异 "+r.changedPixels+" 像素（"+r.changedPercent.toFixed(2)+"%）　·　偏差大于 16 占 "+
      r.percent.toFixed(2)+"%　·　"+peak(r);
    $("delta-local-bounds").textContent="局部差异范围　"+bounds(r.changedBounds)+"　·　偏差大于 16 的范围　"+bounds(r.over16Bounds);
    for(const [id,image] of [["delta-a",active.up],["delta-b",active.local]]){
      const c=$(id);
      c.width=w;c.height=h;
      c.style.imageRendering="pixelated";
      c.style.maxWidth=Math.min(w*4,640)+"px";
      c.getContext("2d").drawImage(image,x,y,w,h,0,0,w,h);
    }
  }
  function update(){
    if(!active || active===lastActive) return;
    lastActive=active;
    const item=payload.items.find(e=>e.key===key&&e.mode===mode);
    if(item===current) return;
    current=item;
    const d=item?.difference;
    panel.hidden=!d;
    if(!d) return;
    $("delta-summary").textContent=d.changedPixels+" 像素（"+d.changedPercent.toFixed(2)+"%）　·　"+peak(d);
    $("delta-bounds").textContent="全部差异范围　"+bounds(d.changedBounds)+"　·　偏差大于 16 的范围　"+bounds(d.over16Bounds);
    $("delta-method").textContent="坐标以整页原图左上角为 (0, 0)，范围含两端。任一 RGB 通道不同计为一个差异像素。按 "+
      d.grid.join(" × ")+" 网格统计，列出平均误差靠前的非零区域，并保留整页最大偏差所在区域。并列峰值按从上到下、从左到右取首个。";
    select.replaceChildren();
    $("delta-tiles").hidden=!d.regions.length;
    for(const r of d.regions){
      const hasPeak=r.maxAt[0]===d.maxAt[0]&&r.maxAt[1]===d.maxAt[1];
      select.add(new Option(bounds(r.bounds)+"　·　平均误差 "+r.mae.toFixed(3)+(hasPeak?"　·　整页峰值":"")));
    }
    preview();
  }
  select.onchange=preview;
  panel.ontoggle=preview;
  // The viewer assigns canvas.width after both originals finish decoding.
  // Reuse its decoded images and skip repeated paints of the same pair.
  new MutationObserver(update).observe($("a"),{attributes:true,attributeFilter:["width"]});
  update();
})();
</script>
"""
