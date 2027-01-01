# SPDX-License-Identifier: GPL-3.0-only
"""Verify and compare the 12 static capture groups in docs/DESKTOP.md.

    python tools/compose-reference/static_summary.py --root target/ref132 base32 33b 34a
    python tools/compose-reference/static_summary.py base32=archive/ref132 33b --json report.json

Release IDs select rust<ID>/ and metrics<ID>.json inside each group. The
first command also reports 33b vs 34a so a long-term gain cannot hide a
regression since the previous release. No build or live binary is needed.
"""
import argparse
from hashlib import sha256
from io import BytesIO
from itertools import combinations
import json
from math import fsum
from pathlib import Path
import re

from capture import REVISION, TARGET, capture_keys, wide_layout
from compare import expanded_rail, measure, read


def group(width, height, density, *, frame=5, routes=False, details=False, rail="glass"):
    return dict(width=width, height=height, density=density, frame=frame,
                routes=routes, details=details, rail=rail)


COMPACT, MEDIUM, WIDE = (720, 1563, 1.75), (1024, 768, 1.25), (1280, 800, 1)
GROUPS = {
    "latestCompact": group(*COMPACT),
    "latestMedium": group(*MEDIUM),
    "latestWide": group(*WIDE),
    "latestStable": group(*WIDE, frame=60),
    "railMedium": group(*MEDIUM, rail="original"),
    "railWide": group(*WIDE, rail="original"),
    "latestRoutes": group(*COMPACT, routes=True),
    "mediumRoutes": group(*MEDIUM, routes=True),
    "wideRoutes": group(*WIDE, routes=True),
    "m600": group(600, 719, 1, routes=True, rail="original"),
    "b660": group(660, 792, 1, routes=True),
    "details": group(*COMPACT, details=True, frame=120),
}
SCOPES = {"全部": (), "排除关于和第三方许可": ("6", "-License"),
          "再排除设置": ("6", "-License", "4")}
COUNTS = ("changedPixels", "over16Pixels")


def scenes(config):
    keys = capture_keys(config["routes"], config["rail"], config["details"])
    return [(mode, key) for mode in ("light", "dark") for key in keys]


def load(path):
    def unique(pairs):
        data = {}
        for key, value in pairs:
            if key in data:
                raise ValueError(f"{path}: 重复字段 {key}")
            data[key] = value
        return data

    try:
        return json.loads(path.read_text(encoding="utf-8"), object_pairs_hook=unique)
    except json.JSONDecodeError as exc:
        raise ValueError(f"{path}: {exc}") from exc


def require(data, expected, path):
    if not isinstance(data, dict):
        raise ValueError(f"{path}: 缺少记录")
    for key, value in expected.items():
        if (key not in data or data[key] != value
                or isinstance(data[key], bool) != isinstance(value, bool)):
            raise ValueError(f"{path}: {key} 应为 {value!r}，实际为 {data.get(key)!r}")


def manifest(directory, engine, config):
    path = directory / "manifest.json"
    info = load(path)
    require(info, dict(engine=engine, **config), path)
    if engine == "compose":
        require(info, {"revision": REVISION}, path)
    elif not isinstance(info.get("revision"), str) or not re.fullmatch("[0-9a-f]{64}", info["revision"]):
        raise ValueError(f"{path}: Rust 程序 SHA-256 无效")
    hashes = info.get("sha256")
    expected = {mode + key + ".png" for mode, key in scenes(config)}
    if not isinstance(hashes, dict) or hashes.keys() != expected:
        raise ValueError(f"{path}: PNG 清单缺样或存在额外样本")
    return info


def metrics(path, config, revision):
    data = load(path)
    w, h, density = config["width"], config["height"], config["density"]
    require(data, dict(upstream=REVISION, rust=revision, wide=wide_layout(w, h, density),
                       railExpanded=expanded_rail(w, density),
                       **{k: config[k] for k in ("density", "frame", "routes", "details", "rail")}), path)
    expected = set(scenes(config))
    rows = {}
    if not isinstance(data.get("items"), list):
        raise ValueError(f"{path}: 缺少 items")
    for row in data["items"]:
        require(row, {"size": [w, h]}, path)
        pair = row.get("mode"), row.get("key")
        if not all(isinstance(x, str) for x in pair) or pair not in expected or pair in rows:
            raise ValueError(f"{path}: 未知或重复样本 {pair}")
        # Discard the large per-tile diagnostics; only whole-image counts
        # and the declared navigation crop contribute to this report.
        detail = row.get("difference")
        if not isinstance(detail, dict):
            raise ValueError(f"{path}: {pair} 缺少 difference")
        rows[pair] = {**row, "difference": {k: detail.get(k) for k in COUNTS}}
    if missing := expected - rows.keys():
        raise ValueError(f"{path}: 缺样 {sorted(missing)}")
    return rows


def png(path, digest):
    raw = path.read_bytes()
    if sha256(raw).hexdigest() != digest:
        raise ValueError(f"{path}: PNG SHA-256 不符")
    return raw


def image(raw, config, path):
    pixels = read(BytesIO(raw))
    if pixels.shape[:2] != (config["height"], config["width"]):
        raise ValueError(f"{path}: PNG 尺寸不符")
    return pixels


def collect(specs, root):
    releases, roots, seen = [], {}, set()
    for spec in specs:
        name, sep, directory = spec.partition("=")
        if not re.fullmatch(r"[A-Za-z0-9][A-Za-z0-9_.-]*", name) or (sep and not directory):
            raise ValueError(f"无效版本或目录 {spec!r}")
        if name.casefold() in seen:
            raise ValueError(f"重复版本 {name}")
        seen.add(name.casefold())
        roots[name] = Path(directory).resolve() if sep else root.resolve()
        releases.append(dict(id=name, items=[]))
    if not releases:
        raise ValueError("请提供至少一个版本编号")

    # Check all manifests before spending time decoding a partial release.
    batches = []
    for label, config in GROUPS.items():
        refs, ports, compose = [], [], None
        for release in releases:
            name = release["id"]
            folder = roots[name] / label
            ref, port = folder / "compose", folder / f"rust{name}"
            if ref not in refs:
                hashes = manifest(ref, "compose", config)["sha256"]
                if compose is not None and hashes != compose:
                    raise ValueError(f"{ref}: Compose 参照 SHA-256 不同")
                compose = hashes
                refs.append(ref)
            info = manifest(port, "rust", config)
            if release.setdefault("sha256", info["revision"]) != info["revision"]:
                raise ValueError(f"{port}: 同一版本混入不同 Rust 程序")
            rows = metrics(folder / f"metrics{name}.json", config, info["revision"])
            ports.append((release, port, info["sha256"], rows))
        batches.append((label, config, refs, compose, ports))
    if len({release["sha256"] for release in releases}) != len(releases):
        raise ValueError("重复版本，多个编号使用同一 Rust 程序 SHA-256")

    # Metrics JSON does not bind per-image hashes. Verify the actual bytes
    # and rescore once per distinct Rust PNG in each matched scene.
    for label, config, refs, compose, ports in batches:
        for mode, key in scenes(config):
            file = mode + key + ".png"
            reference, cache = None, {}
            for ref in refs:
                raw = png(ref / file, compose[file])
                if reference is None:
                    reference = image(raw, config, ref / file)
            for release, port, hashes, rows in ports:
                path, digest = port / file, hashes[file]
                raw = png(path, digest)
                if digest not in cache:
                    cache[digest] = measure(reference, image(raw, config, path), key,
                                            config["density"], config["rail"], localize=True)
                score = cache[digest]
                row = rows[mode, key]
                require(row, dict(mae=score["mae"], nav=score["nav"], percent=score["percent"],
                                  bounds=list(score["bounds"]) if score["bounds"] else None), path)
                counts = {k: score["difference"][k] for k in COUNTS}
                require(row.get("difference"), counts, path)
                release["items"].append(dict(group=label, mode=mode, key=key, rustPng=digest,
                                             composePng=compose[file],
                                             pixels=config["width"] * config["height"],
                                             mae=score["mae"], nav=score["nav"], **counts))
    return releases


def stats(rows):
    pixels = sum(r["pixels"] for r in rows)
    return dict(pairs=len(rows), pixels=pixels, pairMae=fsum(r["mae"] for r in rows) / len(rows),
                pixelMae=fsum(r["mae"] * r["pixels"] for r in rows) / pixels,
                changedPercent=100 * sum(r["changedPixels"] for r in rows) / pixels,
                over16Percent=100 * sum(r["over16Pixels"] for r in rows) / pixels)


def compare_rows(before, after, field):
    improved = tied = 0
    regressions = []
    for a, b in zip(before, after, strict=True):
        if any(a[k] != b[k] for k in ("group", "mode", "key")) or (a[field] is None) != (b[field] is None):
            raise ValueError("样本或测量区域不匹配")
        if a[field] is None:
            continue
        delta = b[field] - a[field]
        if delta > 0:
            regressions.append(dict(group=b["group"], mode=b["mode"], key=b["key"],
                                    before=a[field], after=b[field], delta=delta))
        elif delta < 0:
            improved += 1
        else:
            tied += 1
    regressions.sort(key=lambda r: -r["delta"])
    return dict(improved=improved, tied=tied, regressed=len(regressions), regressions=regressions)


def summary(specs, root):
    releases = collect(specs, root)
    for release in releases:
        release["stats"] = {label: stats([r for r in release["items"] if r["key"] not in skip])
                            for label, skip in SCOPES.items()}
    comparisons = []
    for old, new in combinations(releases, 2):
        a, b = old["items"], new["items"]
        comparisons.append(dict(before=old["id"], after=new["id"],
                                identicalPng=sum(x["rustPng"] == y["rustPng"] for x, y in zip(a, b, strict=True)),
                                whole=compare_rows(a, b, "mae"), nav=compare_rows(a, b, "nav")))
    return dict(upstream=REVISION, groups=GROUPS, releases=releases, comparisons=comparisons)


def table(report):
    print("Compose", report["upstream"])
    for release in report["releases"]:
        print(f"\n{release['id']}  Rust SHA-256 {release['sha256']}")
        print("| 样本 | 图片对数 | 像素总数 | 每对同权 MAE | 每像素同权 MAE | 差异像素 | 通道差 >16 |")
        print("| --- | ---: | ---: | ---: | ---: | ---: | ---: |")
        for label, s in release["stats"].items():
            print(f"| {label} | {s['pairs']} | {s['pixels']:,} | {s['pairMae']:.5f} | "
                  f"{s['pixelMae']:.5f} | {s['changedPercent']:.4f}% | {s['over16Percent']:.4f}% |")
    for change in report["comparisons"]:
        print(f"\n{change['before']} → {change['after']}  Rust PNG 同摘要 {change['identicalPng']} 对")
        for key, label in (("whole", "整页"), ("nav", "底栏或侧栏区域")):
            c = change[key]
            print(f"{label} MAE 下降 {c['improved']} 对，持平 {c['tied']} 对，上升 {c['regressed']} 对")
            for r in c["regressions"][:5]:
                print(f"  {r['group']}/{r['mode']}{r['key']}  {r['before']:.7f} → "
                      f"{r['after']:.7f}  (+{r['delta']:.7f})")


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("releases", nargs="+", metavar="ID[=DIR]")
    parser.add_argument("--root", type=Path, default=TARGET / "ref132")
    parser.add_argument("--json", type=Path, help="输出完整 JSON，指定 - 写入标准输出")
    args = parser.parse_args(argv)
    report = summary(args.releases, args.root)
    if args.json is None:
        table(report)
    else:
        value = json.dumps(report, indent=2, ensure_ascii=False, allow_nan=False)
        if args.json == Path("-"):
            print(value)
        else:
            args.json.parent.mkdir(parents=True, exist_ok=True)
            args.json.write_text(value + "\n", encoding="utf-8")


if __name__ == "__main__":
    try:
        main()
    except (ValueError, OSError) as error:
        raise SystemExit(str(error)) from error
