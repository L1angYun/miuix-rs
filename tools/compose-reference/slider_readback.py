# SPDX-License-Identifier: GPL-3.0-only
"""Inspect archived Miuix Slider recordings. Read-only, no JVM, build or replay."""
import argparse
from dataclasses import dataclass
from hashlib import sha256
import json
import math
from pathlib import Path
import re
import sys

import numpy as np

from control_compare import read_frame


# Hash the sorted mapping of every TSV file name to its exact contents. This
# pins the two input schedules across builds, not the observed image hashes.
PLANS = {
    '68597a616ed10c82103b24f380259d17f0c1506de4232028a90319666c12cb61': ('horizontal', 844),
    '5ae7fd8a2d004d6418ffc8a9edcb6092bf837e189592c411bb328710ba1c62eb': ('additional', 178),
}


def need(ok, message):
    if not ok:
        raise ValueError(message)


@dataclass
class Scene:
    name: str
    vertical: bool
    cross: int
    stages: dict
    events: list
    bounds: list
    centers: dict


def parse_scene(name, body, suite):
    vertical = name.startswith('vertical-')
    stages, events = {}, []
    for row in body.splitlines():
        kind, number, _, event, *xy = row.split('\t')
        if kind == 'capture':
            stages[int(number)] = event
        else:
            x, y = map(int, xy[:2])
            events.append((int(number), event, y if vertical else x, x if vertical else y))
    _, _, start, cross = next(e for e in events if e[1] == 'Press')
    up = [e[2] for e in events if e[1] == 'Release']
    side = int(name.endswith('-upper'))
    if suite == 'horizontal':
        # SliderSection.kt card margin 12 dp, row padding 16 dp, diameter
        # 28 dp. At 1.75x the track centers span x=73.5..646.5 px.
        pair = name.startswith('range')
        stepped = name.endswith('-steps')
        initial = [216.75, 503.25] if pair else [288.375]
        if not stepped:
            initial = [188.1, 531.9] if pair else [245.4]
        final = initial.copy()
        final[0] += up[0] - start
        if stepped:
            final[0] = 73.5 + math.floor((final[0]-73.5)*8/573 + .5)*573/8
        centers = dict(idle=initial, settled=final)
        y0, y1 = (748, 883) if pair else (250, 391)
        dy = 130 if stepped else 0
        bounds = [20, y0+dy, 700, y1+dy]
    else:
        bounds = ([cross-30, 1256, cross+30, 1552] if vertical
                  else [40, cross-82, 680, cross+32])
        if name.startswith('range-overlap-'):
            idle = [188.1, 531.9]
            close = idle.copy()
            close[side] += up[0] - start
            final = close.copy()
            final[side] += up[1] - [e[2] for e in events if e[1] == 'Press'][1]
            centers = dict(idle=idle, apart=close, single=close, both=close, regrab=close, settled=final)
        elif name.startswith('range-cross-'):
            initial = [216.75, 503.25]
            contact = initial[1-side]
            final = sorted([contact, 73.5 + 573 * (1 if side else 7) / 8])
            centers = dict(idle=initial, joined=[contact], split=final, settled=final)
        elif name == 'vertical-disabled':
            centers = {stage: [1523 - .7*236] for stage in stages.values()}
        elif name == 'vertical-free':
            centers = dict(idle=[1452.2], settled=[1452.2 + up[0] - start])
        elif name == 'horizontal-steps':
            centers = dict(idle=[288.375], below=[288.375], settled=[360])
        elif name == 'vertical-magnet':
            centers = dict(idle=[1405], below=[1457], settled=[1464])
        else:
            centers = dict(idle=[1523 - 236*5/6], below=[1523 - 236*4/6], settled=[1405])
    return Scene(name, vertical, cross, stages, events, bounds, centers)


def metadata(folder):
    data = (folder / 'manifest.json').read_bytes()
    m = json.loads(data)
    need(isinstance(m, dict) and re.fullmatch('[a-f0-9]{40}', str(m.get('upstream')))
         and m.get('size') == [720, 1563] and m.get('fps') == 60 and m.get('density') == 1.75,
         f'Unsupported recording: {folder}')
    hashes = m.pop('sha256', None)
    actual = {p.name for p in folder.iterdir() if p.suffix.lower() in ('.tsv', '.png')}
    need(isinstance(hashes, dict) and actual == hashes.keys() and
         all(re.fullmatch('[a-f0-9]{64}', str(h)) for h in hashes.values()),
         f'Missing or extra recording files: {folder}')
    return m, hashes, sha256(data).hexdigest()


def plan(folder, hashes):
    traces = {}
    for name, checksum in hashes.items():
        if name.endswith('.tsv'):
            data = (folder / name).read_bytes()
            need(sha256(data).hexdigest() == checksum, f'Changed trace: {name}')
            traces[name] = data.decode('utf8')
    fingerprint = sha256(json.dumps(traces, sort_keys=True).encode()).hexdigest()
    need(fingerprint in PLANS, f'Unknown or partial slider schedule: {fingerprint}')
    suite, count = PLANS[fingerprint]
    cases = {}
    for line in traces['scenes.tsv'].splitlines()[1:]:
        name = line.split('\t')[0]
        cases[name] = parse_scene(name.split('-', 1)[1], traces[name + '.tsv'], suite)
    images = {f'{name}-{stage}.png' for name, c in cases.items() for stage in c.stages.values()}
    need(len(images) == count and images | traces.keys() == hashes.keys(), 'Incomplete capture list')
    return suite, cases, images


def checked_image(folder, hashes, stem):
    name = stem + '.png'
    rgb, data = read_frame(folder / name)
    need(sha256(data).hexdigest() == hashes[name], f'Changed image: {folder / name}')
    return rgb


def horizontal(rgb, c):
    """Keep the historical coverage estimator for the 844-frame schedule."""
    strip = rgb[c.cross-25:c.cross+26].astype(float)
    white = (strip.min(axis=2) > 245) & (np.ptp(strip, axis=2) < 5)
    edges = np.flatnonzero(np.diff(np.r_[False, white[25], False])).reshape(-1, 2)
    seeds = [(a+b)/2 for a, b in edges if b-a > 24.5 and 61.25 < (a+b)/2 < 658.75]
    blue = strip[:, :, 2] - strip[:, :, 0] > 120
    if len(seeds) != len(c.centers['idle']) or not blue.any():
        return dict(cores=[], ambiguity='unresolved_horizontal_track')
    red = np.bincount(strip[:, :, 0][blue].astype(int)).argmax()
    xx = np.arange(720) + .5
    yy = np.arange(-25, 26)[:, None]
    result = []
    for seed in seeds:
        disk = (xx-seed)**2 + yy**2 < 23**2
        if c.name.endswith('-steps'):
            # Opaque core only. Key points can intersect the outer fringe.
            weights = band = disk & white
        else:
            weights = np.clip((strip[:, :, 0]-red)/(255-red), 0, 1) * disk
            band = weights[22:29]
        radius = math.sqrt(weights.sum()/math.pi)
        if not 14 < radius < 21 or not band.any():
            return dict(cores=[], ambiguity='unexpected_horizontal_shape')
        result.append(dict(axis=float((band*xx).sum()/band.sum()), radius=radius))
    return dict(cores=result, ambiguity=None)


def fit_pair(mask, x, y):
    """Resolve two partial disks only if both arcs and their union fit."""
    h = mask.sum(axis=0)
    left, right = int(.32*len(x)), int(.68*len(x))
    cut = left + int(np.argmin(h[left:right]))
    if h[cut] >= .90 * min(h[:cut].max(), h[cut:].max()):
        return None
    circles = []
    union = np.zeros_like(mask)
    for sl in (slice(0, cut), slice(cut, len(x))):
        segment = mask[:, sl]
        # Fit only exposed upper and lower arcs. A seam is not visible.
        xs = np.tile(x[sl], 2)
        ys = np.r_[y[0] - .5 + segment.argmax(axis=0), y[-1] + .5 - segment[::-1].argmax(axis=0)]
        u, v = xs - xs.mean(), ys - ys.mean()
        a, b, z = np.linalg.lstsq(np.c_[2*u, 2*v, np.ones_like(u)], u*u + v*v, rcond=None)[0]
        radius = math.sqrt(max(0., z+a*a+b*b))
        rms = float(np.mean((np.hypot(u-a, v-b)-radius)**2)**.5)
        cx, cy = float(a + xs.mean()), float(b + ys.mean())
        if rms > .55 or not (14 < radius < 21) or abs(cy - y.mean()) > 1.5:
            return None
        union |= (x - cx)**2 + (y[:, None] - cy)**2 <= radius**2
        circles.append(dict(axis=cx, cross=cy, radius=radius, fitRms=rms))
    if np.count_nonzero(mask != union) > .04 * mask.sum():
        return None
    distance = circles[1]['axis'] - circles[0]['axis']
    if not (14 < distance < sum(p['radius'] for p in circles)):
        return None
    return circles


def components(rgb, c, loose=False):
    # Canonical axis runs left to right. Retain the interior disk of each cap,
    # so a white card cannot extend the white thumb along the center line.
    a = rgb.transpose(1, 0, 2) if c.vertical else rgb
    lo, hi, radius = (1287., 1523., 22.) if c.vertical else (73.5, 646.5, 24.5)
    x0, x1 = int(lo-radius), int(hi+radius)
    y0 = c.cross - 26
    band = a[y0:y0+52, x0:x1]
    r, g, b = band.transpose(2, 0, 1)
    x = np.arange(x0, x1) + .5
    y = np.arange(y0, y0+52) + .5
    cap = (x - np.clip(x, lo, hi))**2 + (y[:, None] - c.cross)**2 < (radius-1.5)**2
    if c.name == 'vertical-disabled':
        dark = int(band[26, 150, 0]) < 150
        if dark:
            mask = (r >= (85 if loose else 96)) & (g >= 105) & (b >= 132)
        else:
            mask = (r >= (215 if loose else 235)) & (g >= 243) & (b >= 248)
    else:
        mask = ((r >= 202) & (g >= 220) & (b >= 245)) if loose else (band.min(axis=2) >= 249)
    mask &= cap
    spans = np.flatnonzero(np.diff(np.r_[False, mask.sum(axis=0) >= 4, False])).reshape(-1, 2)
    result = []
    for start, stop in spans:
        iy, ix = np.nonzero(mask[:, start:stop])
        if len(ix) < 350:
            continue
        xx, yy = x[ix + start], y[iy]
        aspect = float(xx.std() / max(.01, yy.std()))
        if c.name.startswith('range') and aspect > 1.2 and stop-start > 42:
            pair = fit_pair(mask[:, start:stop], x[start:stop], y)
            if pair is not None:
                result.extend(pair)
                continue
        result.append(dict(axis=float(xx.mean()), cross=float(yy.mean()),
                           radius=math.sqrt(len(ix) / math.pi), aspect=aspect))
    return result


def additional(rgb, c):
    hard, soft = components(rgb, c), components(rgb, c, True)
    error = None
    if not hard or len(hard) != len(soft):
        error = 'missing_or_threshold_sensitive'
    elif any(abs(a['axis'] - b['axis']) > .5 or abs(a['cross'] - b['cross']) > .5
             for a, b in zip(hard, soft)):
        error = 'unstable_center'
    elif any(not .91 < a.get('aspect', 1) < 1.09 for a in hard):
        error = 'elongated_or_merged'
    elif any(abs(a['cross']-c.cross) > 1.5 or not 13.5 < a['radius'] < 21 for a in hard):
        error = 'unexpected_shape'
    return dict(cores=[] if error else hard, ambiguity=error)


def press_geometry(c, sample, event):
    _, _, axis, cross = event
    r = 22. if c.vertical else 24.5
    lo, hi = (1287, 1523) if c.vertical else (73.5, 646.5)
    if sample['ambiguity'] or not sample['cores']:
        return None
    return [abs(axis - p['axis']) <= 1.22*r and abs(cross - p.get('cross', c.cross)) <= r
            and lo-r <= axis <= hi+r for p in sample['cores']]


def early_response(before, during, owner):
    if before['ambiguity'] or during['ambiguity'] or len(during['cores']) != len(before['cores']):
        return None
    if len(before['cores']) <= owner:
        return None
    a, b = before['cores'][owner], during['cores'][owner]
    return abs(b['axis'] - a['axis']) > 2 or b['radius'] / a['radius'] > 1.018


def check(c, samples):
    issues = []

    def flag(stage, reason):
        issues.append([stage, reason])

    disabled = c.name == 'vertical-disabled'
    expected = c.centers
    for stage, s in samples.items():
        if s['ambiguity']:
            flag(stage, s['ambiguity'])
            continue
        if stage not in expected and c.name.startswith('range'):
            if stage != 'handoff' and len(s['cores']) != 2:
                flag(stage, 'unresolved_pair')
            if stage == 'early' and c.name.startswith('range-cross-') and len(s['cores']) == 2:
                fixed = int(c.name.endswith('lower'))
                if abs(s['cores'][fixed]['axis'] - c.centers['idle'][fixed]) > 1.25:
                    flag(stage, 'stationary_endpoint_moved')
        if stage in expected:
            if len(s['cores']) != len(expected[stage]):
                flag(stage, 'wrong_visible_count')
            elif any(abs(p['axis'] - q) > 1.25 for p, q in zip(s['cores'], expected[stage])):
                flag(stage, 'wrong_visible_position')
        if disabled and s['activePixels'] > 0:
            flag(stage, 'disabled_changed')

    presses = [e for e in c.events if e[1] == 'Press']
    owner = int(c.name.endswith('-upper'))
    if disabled:
        if not samples['idle']['pressOnTrack']:
            flag('idle', 'disabled_probe_off_track')
        return issues

    hits = press_geometry(c, samples['idle'], presses[0])
    samples['idle']['firstPressHits'] = hits
    wanted = [i == owner for i in range(len(c.centers['idle']))]
    if hits is None:
        flag('idle', 'initial_hit_indeterminate')
    elif hits != wanted:
        flag('idle', 'initial_geometry_miss')
    else:
        # The first paint after Press can be almost identical to idle. Use the
        # first capture >= 2 frames later, while still pressed and before release.
        up = next(e[0] for e in c.events if e[1] == 'Release')
        stage = next(label for frame, label in c.stages.items() if presses[0][0]+2 <= frame < up)
        response = early_response(samples['idle'], samples[stage], owner)
        samples[stage]['earlyResponse'] = response
        if response is not True:
            flag(stage, 'early_response_unreadable' if response is None else 'no_early_visual_response')
    first = next(stage for stage in ('apart', 'joined', 'settled') if stage in expected)
    before, after = samples['idle']['cores'], samples[first]['cores']
    if len(before) == len(after) and before and all(abs(p['axis'] - q['axis']) < 1 for p, q in zip(before, after)):
        flag(first, 'first_drag_no_effect')
    if 'below' in samples:
        # The first horizontal step is deliberately below threshold. Hover can
        # enlarge the knob even if the press was lost. Check drag-only feedback.
        idle = samples['settled']['neutral']
        held = samples['below']['neutral']
        if max(np.ptp(idle), np.ptp(held)) > 2 or min(idle) - max(held) < 2:
            flag('below', 'drag_overlay_not_confirmed')

    if first == 'apart':
        base = samples['apart']['cores']
        for stage in ['single', 'both', 'regrab']:
            at = next(f for f, name in c.stages.items() if name == stage)
            event = next(e for e in reversed(c.events) if e[0] <= at)
            want = wanted if stage == 'single' else [True, True]
            current = samples[stage]
            hit = press_geometry(c, current, event)
            current['geometricHits'] = hit
            if hit != want:
                flag(stage, 'overlap_geometry_miss')
            if (len(base) != 2 or len(current['cores']) != 2 or
                    samples['apart']['ambiguity'] or current['ambiguity']):
                flag(stage, 'overlap_unreadable')
                continue
            ratios = [p['radius']/q['radius'] for p, q in zip(current['cores'], base)]
            current['radiusRatios'] = ratios
            # Retain a dead band around the midpoint of the two target scales.
            if any(not .965 < r < 1.17 or abs(r - 1.0635) < .018 for r in ratios):
                flag(stage, 'hover_radius_inconclusive')
            elif [r > 1.0635 for r in ratios] != want:
                flag(stage, 'wrong_hover_state')
        if len(base) == len(samples['settled']['cores']) == 2:
            delta = [p['axis'] - q['axis'] for p, q in zip(samples['settled']['cores'], base)]
            move = next(e for e in c.events if e[1] == 'Move' and e[0] > presses[1][0])
            if abs(delta[owner] - (move[2] - presses[1][2])) > 1.5 or abs(delta[1-owner]) > 1.5:
                flag('settled', 'regrab_owner_or_offset')
    return issues


def scene_samples(suite, name, c, folder, hashes):
    rows, regions = {}, {}
    left, top, right, bottom = c.bounds
    for number, stage in c.stages.items():
        rgb = checked_image(folder, hashes, name + '-' + stage)
        area = regions[stage] = rgb[top:bottom, left:right].copy()
        s = horizontal(rgb, c) if suite == 'horizontal' else additional(rgb, c)
        if 'below' in c.stages.values() and stage in ('below', 'settled'):
            x, y = (c.cross, 1297) if c.vertical else (603, c.cross)
            s['neutral'] = np.median(rgb[y-2:y+3, x-2:x+3], axis=(0, 1)).tolist()
        if c.name == 'vertical-disabled':
            if stage == 'idle':
                pt = next(e[2] for e in c.events if e[1] == 'Press')
                s['pressOnTrack'] = bool(np.linalg.norm(rgb[pt, c.cross].astype(float)-rgb[pt, left]) > 15)
            s['activePixels'] = int(np.count_nonzero((area != regions['idle']).any(axis=2)))
        rows[stage] = dict(s, frame=number)
    return rows, regions


def compare(a, b, ref, native):
    row = dict(regionMae=float(np.abs(np.subtract(ref, native, dtype=np.int16)).mean()))
    if a['ambiguity'] or b['ambiguity'] or not a['cores'] or len(a['cores']) != len(b['cores']):
        return dict(row, error='unpaired_geometry')
    pairs = list(zip(a['cores'], b['cores']))
    row['center'] = [abs(p['axis'] - q['axis']) for p, q in pairs]
    row['radius'] = [abs(p['radius'] - q['radius']) for p, q in pairs]
    if max(row['center']) > 1.25 or max(row['radius']) > .75:
        row['error'] = 'axis_or_radius_divergence'
    return row


def summary(rows, horizontal_only):
    # Keep every image in region MAE, even if geometry cannot be recovered.
    paired = [r for r in rows if 'center' in r]
    result = dict(captures=len(rows), paired=len(paired),
                  regionMae=float(np.mean([r['regionMae'] for r in rows])))
    if len(rows) == len(paired):
        # Historically the horizontal lab scores the first knob only. Both
        # visible endpoints remain available in the detailed per-frame rows.
        for key in ('center', 'radius'):
            values = [v for r in paired for v in (r[key][:1] if horizontal_only else r[key])]
            result[key + 'MaePx'] = float(np.mean(values))
            result[key + 'MaxPx'] = max(values)
        result['scoredCores'] = len(values)
    return result


def inspect(compose, versions, *, details=False, inventory=False):
    meta, hashes, signature = metadata(compose)
    suite, cases, images = plan(compose, hashes)
    report = dict(suite=suite, upstream=meta['upstream'], captures=len(images), inventoryOnly=inventory)
    engines = []
    for folder in [compose, *versions]:
        if folder == compose:
            files, identity = hashes, signature
        else:
            native, files, _ = metadata(folder)
            identity = native.pop('rust', '')
            need(re.fullmatch('[a-f0-9]{64}', str(identity)) and native.pop('reference', None) == signature
                 and native == meta and images == files.keys(), f'Unpaired version: {folder}')
        result = dict(folder=str(folder), sha256=identity, issues=[])
        engines.append((folder, files, result))
    report['compose'] = engines[0][2]
    report['rust'] = [engine[2] for engine in engines[1:]]
    if inventory:
        return report
    for name, c in cases.items():
        for i, (folder, files, result) in enumerate(engines):
            samples, areas = scene_samples(suite, name, c, folder, files)
            result['issues'].extend([name, *item] for item in check(c, samples))
            if not i:
                baseline, crops = samples, areas
            for stage, sample in samples.items():
                stem = name + '-' + stage
                if c.name in ('slider', 'range') and files[stem + '.png'] != files[name + '-dense-' + stage + '.png']:
                    result['issues'].append([name, stage, 'repeated_capture_changed'])
                if i:
                    row = compare(baseline[stage], sample, crops[stage], areas[stage])
                    if 'error' in row:
                        result['issues'].append([name, stage, row['error']])
                    result.setdefault('pairs', {})[stem] = row
                if details:
                    result.setdefault('samples', {})[stem] = sample
    for result in report['rust']:
        pairs = result['pairs']
        result['all'] = summary(list(pairs.values()), suite == 'horizontal')
        if suite == 'horizontal':
            unique = [v for k, v in pairs.items() if cases[k.rsplit('-', 1)[0]].name not in ('slider', 'range')]
            result['nonRepeated'] = summary(unique, True)
        if not details:
            del result['pairs']
    return report


def main():
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument('roots', nargs='*', type=Path, help='archives containing compose/ and [build-*/]rust/')
    p.add_argument('--compose', type=Path, help='standalone Compose recording directory')
    p.add_argument('--rust', action='append', type=Path, default=[], help='repeat for independent replay directories')
    p.add_argument('--details', action='store_true', help='include all measurements in stdout JSON')
    p.add_argument('--inventory', action='store_true', help='check manifests and TSVs only, without reading PNG bytes')
    args = p.parse_args()
    if args.compose and not args.roots:
        groups = [(args.compose, args.rust)]
    elif args.roots and not args.compose and not args.rust:
        groups = [(r / 'compose', [d for d in [r / 'rust', *sorted(r.glob('build-*/rust'))] if d.is_dir()])
                  for r in args.roots]
    else:
        p.error('supply archive roots or --compose with optional --rust directories')
    results = []
    for compose, versions in groups:
        paths = [p.resolve(strict=True) for p in [compose, *versions]]
        need(len(set(paths)) == len(paths), 'Each recording directory must be distinct')
        results.append(inspect(paths[0], paths[1:], details=args.details, inventory=args.inventory))
    print(json.dumps(results, allow_nan=False, indent=2))
    return 2 if any(e['issues'] for r in results for e in [r['compose'], *r['rust']]) else 0


if __name__ == '__main__':
    try:
        raise SystemExit(main())
    except (OSError, ValueError, KeyError) as exc:
        sys.exit(f'Invalid slider recording: {exc}')
