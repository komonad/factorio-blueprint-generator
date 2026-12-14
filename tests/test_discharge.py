import unittest
from pathlib import Path

from fbg.benchmarks.discharge import LOOKBACK, WAIT, Tick, analyse, focus, records

DATA = Path(__file__).resolve().parents[1] / "docs" / "figures"


class DischargeTests(unittest.TestCase):
    @staticmethod
    def trace():
        # The first measured stack follows a gap that begins during warmup.
        idle = Tick(4, WAIT, 0, 300, 12, 16, 0, 0, 0, 0, 0)
        rows = dict.fromkeys(range(-LOOKBACK, 61), idle)
        for t in range(-20, -12):
            rows[t] = idle._replace(
                status="working", held=4 if t >= -16 else 0, dy256=-100, open_midpoint=int(t in (-16, -15))
            )
        for uid, t in enumerate([-2, *range(2, 61, 2)], 1):
            rows[t - 10] = rows[t - 10]._replace(next_id=uid)
            rows[t] = rows[t]._replace(outlet_id=uid)
        return rows

    def test_gap_crossing_warmup_does_not_count_as_a_deficit_second(self):
        report, (event,) = analyse(self.trace(), {}, [120])
        self.assertEqual(report["deficit_seconds"], 0)
        self.assertEqual(report["wait_ticks"], 60)
        self.assertEqual(report["open_ticks"], 0)
        self.assertEqual(report["gap_open_ticks"], 2)
        self.assertEqual((event["outlet_before"], event["outlet_after"]), (-2, 2))
        self.assertEqual((event["next_before"], event["next_after"]), (-12, -8))
        self.assertEqual(event["open_ticks"], "-16 -15")
        self.assertEqual(event["hand_returned"] - event["hand_emptied"], 8)

    def test_missing_duplicate_and_mismatched_observations_are_rejected(self):
        rows = self.trace()
        with self.assertRaisesRegex(ValueError, "every second"):
            analyse(rows, {}, [116])
        with self.assertRaisesRegex(ValueError, "unmatched stack"):
            analyse(rows | {-8: rows[-8]._replace(next_id=0)}, {}, [120])
        with self.assertRaisesRegex(ValueError, "twice"):
            analyse(rows | {-8: rows[-8]._replace(next_id=1)}, {}, [120])
        del rows[5]
        with self.assertRaisesRegex(ValueError, "incomplete trace"):
            analyse(rows, {}, [120])

    def test_incomplete_lead_in_does_not_create_an_inferred_cycle(self):
        rows = self.trace()
        with self.assertRaisesRegex(ValueError, "left-truncated outlet interval"):
            analyse(rows | {-2: rows[-2]._replace(outlet_id=0)}, {}, [120])
        with self.assertRaisesRegex(ValueError, "unmatched stack"):
            analyse(rows | {-12: rows[-12]._replace(next_id=0)}, {}, [120])
        missing = {t: row._replace(held=4) for t, row in rows.items()}
        with self.assertRaisesRegex(ValueError, "left-truncated hand cycle"):
            analyse(missing, {}, [120])

    def test_bypass_separates_upstream_stacks_from_last_hand(self):
        rows = self.trace()
        for t in range(2, 61, 4):
            rows[t - 10] = rows[t - 10]._replace(next_id=0, upstream_a=rows[t].outlet_id)
        report, events = analyse(rows, {}, [120])
        self.assertEqual(report["mode"], "spur")
        self.assertEqual(report["upstream_stacks"], 15)
        self.assertEqual(report["last_hand_stacks"], 15)
        self.assertEqual(report["max_interval"], 4)
        self.assertEqual(events, [])

    def test_paired_layouts_keep_probe_coordinates_and_marginal_timing(self):
        designs = {r["layout"]: r for r in records(DATA / "paper-duo-designs.csv")}
        groups = {}
        positions = {}
        for r in records(DATA / "paper-discharge.csv"):
            design = designs[r["layout"]]
            self.assertEqual(design["sha256"], r["blueprint_sha256"])
            item = r["product"]
            (probe,) = focus(design["blueprint"], [item])
            self.assertEqual(probe, positions.setdefault(item, probe))
            key = item, r["mode"]
            groups.setdefault(key, []).append(r["timing_sha256"])
        self.assertEqual(len(groups), 4)
        for digests in groups.values():
            self.assertEqual(len(digests), 2)
            self.assertEqual(digests[0], digests[1])

    def test_direct_gap_openings_are_reconstructible_from_the_archived_cycles(self):
        gaps = list(records(DATA / "paper-discharge-gaps.csv"))
        for entry in records(DATA / "paper-discharge.csv"):
            pair = [g for g in gaps if g["layout"] == entry["layout"] and g["product"] == entry["product"]]
            if entry["mode"] == "spur":
                self.assertEqual(pair, [])
                continue
            openings = set()
            for gap in pair:
                start = int(gap["hand_emptied"])
                end = int(gap["hand_returned"])
                ticks = [start + i for i, v in enumerate(gap["open_midpoint"].split()) if v == "1"]
                self.assertEqual(ticks, list(map(int, gap["open_ticks"].split())))
                self.assertTrue(ticks)
                self.assertTrue(openings.isdisjoint(ticks))
                openings.update(ticks)
                self.assertEqual(int(gap["outlet_before"]) - int(gap["next_before"]), 36)
                self.assertEqual(int(gap["outlet_after"]) - int(gap["next_after"]), 36)
                self.assertEqual(end - start, 8)
                for tick in ticks:
                    i = tick - start
                    self.assertGreaterEqual(int(gap["stock"].split()[i]), 8)
                    self.assertNotEqual(gap["status"].split()[i], WAIT)
                    self.assertLess(int(gap["dy256"].split()[i]), 256)
                    held = gap["held"].split()
                    self.assertGreaterEqual(int(held[i]), int(held[i - 1]))
            self.assertEqual(len(openings), int(entry["gap_open_ticks"]))
            self.assertEqual(sum(t > 0 for t in openings), int(entry["open_ticks"]))
