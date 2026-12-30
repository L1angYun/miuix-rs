# SPDX-License-Identifier: GPL-3.0-only
"""Wheel-only order, clock and intervention checks without a JVM or a device."""
from pathlib import Path
import unittest
from unittest.mock import patch

import wheel_boundary as w


class WheelBoundaryTests(unittest.TestCase):
    def test_reverse_changes_scene_order_only(self):
        names = w.ORDERS["reverse"]
        header = "scene\tframe\tpage\tposition\tbodyTopPx\n"
        data = header+"".join(f"{name}-scroll\t{i}\tHome\t0\t360\n" for name in names for i in (3, 4))
        with patch.object(Path, "read_text", return_value=data):
            self.assertEqual(list(w.timeline(Path("raw"), names, 4)), w.NAMES[::-1])
            with self.assertRaises(ValueError):
                w.timeline(Path("raw"), w.NAMES, 4)

    def test_stop_uses_one_render_and_one_clock(self):
        header = "\t".join(["frame", "phase", "ms", *w.MODEL])
        phases = [(3, "rendered"), (4, "beforeScroll"), (4, "afterScroll"), (4, "rendered"),
                  *((5, phase) for phase in w.PHASES)]
        data = "\n".join([header, *(f"{i}\t{p}\t{w.g.nanos(i)//1_000_000}\t0\t-74\t0\t0\t0\t186"
                                    for i, p in phases)])
        with patch.object(Path, "read_text", return_value=data):
            self.assertEqual(list(w.observations(Path("model"), 5, w.MODEL)), phases)
        for invalid in (data.replace("measure\t83", "measure\t84"), data.replace("notify", "reread"),
                        data.replace("afterScroll", "rendered"), data.replace("-74", "NaN")):
            with patch.object(Path, "read_text", return_value=invalid), self.assertRaises(ValueError):
                w.observations(Path("model"), 5, w.MODEL)

    def test_remeasurement_never_replaces_a_raw_value(self):
        def tracks(dy):
            return {n: [0, 0, dy] for n in w.NAMES}

        def sample(dy):
            return dict(bodyPx=dy, beforePadding=186-dy, paddingPx=dy, barHeight=138,
                        firstIndex=0, heightOffset=-47.825, scrollPx=0, residualPx=0)

        probe = dict(events={}, previousBarHeight=175,
                     samples={p: sample(48 if p == "measure" else 11) for p in w.PHASES})
        with (patch.object(w, "seed", return_value=tracks(11)),
              patch.object(w, "raw", side_effect=[tracks(11), tracks(48)]),
              patch.object(w, "terminal", return_value=probe),
              patch.object(Path, "read_bytes", return_value=b"timer"),
              patch.object(Path, "read_text", lambda p, *a: "\n".join(w.ORDERS[p.parent.name.split("-")[-1]]))):
            report = w.analyze(Path("data"), Path("origin"), [5])
        self.assertEqual(report["recorded"], tracks(11))
        self.assertEqual(report["raw"]["forward"], tracks(11))
        self.assertEqual(report["rawOrderDifferences"][w.NAMES[0]], [5])
        stats = report["terminalSummary"]
        self.assertEqual(stats["instrumentedVsRaw"], 6)
        self.assertEqual(stats["rereadBodyChanges"], 0)
        self.assertEqual(stats["notifyBodyChanges"], 0)
        self.assertEqual(stats["measureBodyChanges"], 12)
        self.assertEqual(stats["previousToCurrentHeight"], 12)

    def test_orders_and_stops_run_in_separate_processes(self):
        app = w.c.BUILD/"example/shared"
        flags = ["-Djava.awt.headless=true", "-Dkotlinx.coroutines.main.delay=true", "-cp",
                 (app/"build/libs/shared-desktop.jar").as_posix(), "GestureProbeKt"]
        with (patch.object(w.c, "run") as run, patch.object(w.c, "digest", return_value="digest"),
              patch.object(w.c, "check_prepared"), patch.object(Path, "mkdir"),
              patch.object(Path, "write_text"), patch.object(Path, "read_text", return_value="\n".join(flags))):
            w.launch(Path("data"), Path("tmp"), (5, 70), None)
        self.assertEqual([call.args[-2:] for call in run.call_args_list[1:]],
                         [(s, order) for s in ("raw", 5, 70) for order in ("forward", "reverse")])


if __name__ == "__main__":
    unittest.main()
