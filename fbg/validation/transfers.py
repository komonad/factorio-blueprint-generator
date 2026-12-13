"""Verify factory chains by connecting real output and input inventories in a shared lab."""

from __future__ import annotations

from collections import Counter
from fractions import Fraction as F
from math import ceil, lcm

from fbg.config import Job
from fbg.planning.catalog import catalog
from fbg.runtime import write_json
from fbg.validation.simulation import replay, test


def contracts(network):
    """A direct contract connects a net export to a net import without a local split."""
    requests = []
    issues = []
    for r in network["shipments"]:
        a, b, k = r["origin"], r["destination"], r["item"]
        src, dst = network["sites"][a], network["sites"][b]
        if (
            k not in src["production"]["targets"]
            or k in src["demand_s"]
            or k in src["imports_s"]
            or k not in dst["production"]["inputs"]
            or k in dst["purchased_s"]
            or k in dst["exports_s"]
            or k in dst["demand_s"]
        ):
            issues.append(f"{a} to {b}: {k} needs a shared or transshipment port")
        if k in catalog().data["spoil_ticks"]:
            issues.append(f"{a} to {b}: {k} needs a freshness-preserving cargo buffer")
        batch = r["per_launch"] or catalog().data["cargo"][k]["stack"]
        period = F(3600 * batch) / F(r["exact_per_min"])
        requests.append(
            dict(
                origin=a,
                destination=b,
                item=k,
                batch=batch,
                period=float(period),
                delay=ceil(r["travel_s"] * 60),
            )
        )
    return requests, issues


def sample_duration(network, default):
    """Prefer whole shipping and stack periods within twice the ordinary sample window."""
    periods = []
    for r in network["shipments"]:
        batch = r["per_launch"] or catalog().data["cargo"][r["item"]]["stack"]
        periods.append((F(60 * batch) / F(r["exact_per_min"])).numerator)
    for site in network["sites"].values():
        for k, q in site["demand_s"].items():
            stack = min(catalog().max_stack, catalog().data["stack_sizes"].get(k, 16))
            periods.append((stack / F(str(q))).numerator)
    interval = lcm(*periods)
    return interval * ceil(default / interval) if interval <= default * 2 else default


def check_inventory(snapshot):
    """Reconcile in-flight cargo and finite buffers against the game production counters."""
    dispatched, arrived = Counter(), Counter()
    for r in snapshot["shipments"]:
        if not (
            r["departures"] * r["batch"] == r["dispatched"] == r["arrived"] + r["in_transit"]
            and r["arrivals"] * r["batch"] == r["arrived"]
            and r["in_transit"] >= 0
        ):
            raise ValueError(f"unbalanced cargo transfer for {r['item']}")
        dispatched[r["origin"] + "/" + r["item"]] += r["dispatched"]
        arrived[r["destination"] + "/" + r["item"]] += r["arrived"]
    if snapshot["sources"].keys() != dispatched.keys() or snapshot["destinations"].keys() != arrived.keys():
        raise ValueError("cargo ports differ from routes")
    for key, port in snapshot["sources"].items():
        if not (dispatched[key] + port["waiting"] == port["withdrawn"] <= port["produced"]):
            raise ValueError(f"cargo exceeds output at {key}")
    for key, port in snapshot["destinations"].items():
        if (
            arrived[key] != port["inserted"] + port["waiting"]
            or port["inserted"] < port["used"] + port["stored"]
        ):
            raise ValueError(f"cargo supply mismatch at {key}")


def assess(network, report):
    """Acceptance concerns terminal demand. Upstream export belts may stall on full buffers."""
    initial, final = report["cargo"]["initial"], report["cargo"]["final"]
    check_inventory(initial)
    check_inventory(final)
    loads = []
    passed = True
    for a, b, r in zip(initial["shipments"], final["shipments"], network["shipments"], strict=True):
        if any(a[key] != b[key] or a[key] != r[key] for key in ("origin", "destination", "item")):
            raise ValueError("cargo contract mismatch")
        received = b["arrived"] - a["arrived"]
        required = F(r["exact_per_min"]) * report["seconds"] // (60 * b["batch"])
        deliveries = b["arrivals"] - a["arrivals"]
        complete = deliveries >= max(1, required)
        passed &= complete
        loads.append(
            dict(
                origin=b["origin"],
                destination=b["destination"],
                item=b["item"],
                loads=deliveries,
                minimum_loads=max(1, required),
                passed=complete,
                received=received,
                target_s=r["per_min"] / 60,
                received_s=received / report["seconds"],
            )
        )
    outputs = []
    for case in report["cases"]:
        site = network["sites"][case["id"]]
        if case["errors"]:
            passed = False
        for k, required in site["demand_s"].items():
            sinks = [t for t in case["outputs"] if t["name"] == k]
            if abs(sum(t["target"] for t in sinks) - required) > 1e-7:
                raise ValueError(f"outlet target mismatch at {case['id']} for {k}")
            ok = bool(sinks) and all(t["passed"] for t in sinks)
            passed &= ok
            outputs.append(
                dict(
                    surface=case["id"],
                    item=k,
                    target_s=required,
                    passed=ok,
                    total=sum(t["total"] for t in sinks),
                    produced=case["flows"][k]["produced"],
                    used=case["flows"][k]["used"],
                    rate_s=sum(t["rate"] for t in sinks),
                )
            )
    return dict(status="verified" if passed and outputs else "failed", outputs=outputs, deliveries=loads)


def verify(network, folder, *, warmup=None, seconds=None):
    requests, issues = contracts(network)
    if not requests:
        return dict(status="local")
    if issues:
        return dict(status="planning-only", issues=issues)
    cases = []
    for name, site in network["sites"].items():
        if site["job"] is not None:
            md, _ = replay(folder / name, name)
            cases.append(md)
    defaults = Job()
    warmup = defaults.warmup if warmup is None else warmup
    seconds = sample_duration(network, defaults.seconds) if seconds is None else seconds
    report = test(
        cases,
        warmup,
        seconds,
        levels=next(iter(network["sites"].values()))["production"]["levels"],
        job="network",
        shipments=requests,
        activity=True,
        quiet=True,
    )
    report["contracts"] = requests
    report["linked"] = assess(network, report)
    write_json(folder / "linked.json", report)
    return report["linked"] | dict(seconds=seconds, warmup=warmup)
