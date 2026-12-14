"""Verify factory chains by connecting real output and input inventories in a shared lab."""

from __future__ import annotations

from collections import Counter
from fractions import Fraction as F
from math import ceil, lcm

from fbg.board import decode
from fbg.config import Job
from fbg.planning.catalog import catalog
from fbg.runtime import write_json
from fbg.validation.simulation import replay, set_environment, test
from fbg.validation.throughput import continuity
from fbg.validation.utilization import unreported


def contracts(network):
    """A direct contract connects a net export to a net import without a local split."""
    requests = []
    issues = [
        f"startup inventory needed on {site}: {blocked}"
        for site, blocked in network.get("startup_blocked", {}).items()
    ]
    for r in network["shipments"]:
        a, b, k = r["origin"], r["destination"], r["item"]
        src, dst = network["sites"][a], network["sites"][b]
        if (
            src["job"] is None
            or dst["job"] is None
            or k not in src["production"]["targets"]
            or k in src["demand_s"]
            or k in src["production"].get("surplus_s", {})
            or k in src["imports_s"]
            or k not in dst["production"]["inputs"]
            or k in dst["purchased_s"]
            or k in dst["exports_s"]
            or k in dst["demand_s"]
        ):
            issues.append(f"{a} to {b}: {k} needs a shared or transshipment port")
        lifetime = catalog().data["spoil_ticks"].get(k)
        batch = r["per_launch"] or catalog().data["cargo"][k]["stack"]
        period = F(3600 * batch) / F(r["exact_per_min"])
        requests.append(
            dict(
                origin=a,
                destination=b,
                item=k,
                batch=batch,
                period=float(period),
                delay=r.get("travel_ticks", ceil(r["travel_s"] * 60)),
                **({"lifetime": lifetime} if lifetime else {}),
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
            if k in catalog().fluids:
                continue
            stack = min(catalog().max_stack, catalog().data["stack_sizes"].get(k, 16))
            periods.append((stack / F(str(q))).numerator)
    interval = lcm(*periods)
    return interval * ceil(default / interval) if interval <= default * 2 else default


def account_transfers(report):
    """Restore hidden transfers from fixed, nonproductive crafts at both snapshot boundaries."""
    before, after = report["cargo"]["initial"], report["cargo"]["final"]
    cases = {c["id"]: c for c in report["cases"]}
    for group, fields in (("sources", ("produced",)), ("destinations", ("produced", "used"))):
        for key, end in after[group].items():
            surface, item = key.split("/", 1)
            machines = cases[surface]["machines"]
            for field in fields:
                used = field == "used"
                total = unreported(machines, item, consumed=used, lifetime=True)
                if not total:
                    continue
                change = unreported(machines, item, consumed=used)
                for port, amount in ((before[group][key], total - change), (end, total)):
                    raw = port.setdefault("reported_" + field, port[field])
                    port[field] = raw + amount


def check_inventory(snapshot):
    """Reconcile in-flight cargo and finite buffers against the game production counters."""
    dispatched, arrived = Counter(), Counter()
    for r in snapshot["shipments"]:
        rejected = r.get("rejected", 0)
        if not (
            r["batch"] > 0
            and r["departures"] >= r["arrivals"] >= 0
            and rejected >= 0
            and rejected % r["batch"] == 0
            and r["departures"] * r["batch"] == r["dispatched"] == r["arrived"] + r["in_transit"] + rejected
            and r["arrivals"] * r["batch"] == r["arrived"]
            and 0 <= r["in_transit"] <= r["batch"] * r["flight_limit"]
        ):
            raise ValueError(f"unbalanced cargo transfer for {r['item']}")
        dispatched[r["origin"] + "/" + r["item"]] += r["dispatched"]
        arrived[r["destination"] + "/" + r["item"]] += r["arrived"]
    if snapshot["sources"].keys() != dispatched.keys() or snapshot["destinations"].keys() != arrived.keys():
        raise ValueError("cargo ports differ from routes")
    for key, port in snapshot["sources"].items():
        if not (
            min(port["waiting"], port.get("expired", 0)) >= 0
            and dispatched[key] + port["waiting"] + port.get("expired", 0)
            == port["withdrawn"]
            <= port["produced"]
        ):
            raise ValueError(f"cargo exceeds output at {key}")
    for key, port in snapshot["destinations"].items():
        if (
            min(port["inserted"], port["waiting"], port["used"], port["stored"], port.get("expired", 0)) < 0
            or arrived[key] != port["inserted"] + port["waiting"] + port.get("expired", 0)
            or port["inserted"] < port["stored"]
            or port.get("produced", 0) < 0
            or port["inserted"] + port.get("produced", 0) < port["used"] + port["stored"]
        ):
            raise ValueError(f"cargo supply mismatch at {key}")


def receiving_flows(network, report):
    """Separate locally made ingredients from cargo injected at a shared consumer."""
    before = report["cargo"]["initial"]["destinations"]
    after = report["cargo"]["final"]["destinations"]
    if before.keys() != after.keys():
        raise ValueError("cargo destinations changed during sampling")
    cases = {case["id"]: case for case in report["cases"]}
    mixes = []
    for key, end in after.items():
        surface, item = key.split("/", 1)
        supply = network["sites"][surface]["production"]["materials"][item]
        start = before[key]
        if "produced" not in start and "produced" not in end and not supply.get("internal_supply_s"):
            continue
        if "produced" not in start or "produced" not in end:
            raise ValueError(f"missing local production counts at {key}")
        observed = {k: end[k] - start[k] for k in ("produced", "used", "inserted")}
        flow = cases[surface]["flows"].get(item, {})
        if min(observed.values()) < 0 or any(
            end.get("reported_" + k, end[k]) - start.get("reported_" + k, start[k]) != flow.get(k)
            for k in ("used", "produced")
        ):
            raise ValueError(f"inconsistent production counters at {key}")
        if not supply.get("internal_supply_s"):
            if end["produced"]:
                raise ValueError(f"unexpected local production at {key}")
            continue
        mixes.append(
            dict(
                surface=surface,
                item=item,
                local_target_s=sum(supply["internal_supply_s"].values()),
                import_target_s=supply["rate_s"],
                **observed,
                inventory_change=observed["inserted"] + observed["produced"] - observed["used"],
            )
        )
    return mixes


def assess(network, report):
    """Acceptance concerns terminal demand. Upstream export belts may stall on full buffers."""
    initial, final = report["cargo"]["initial"], report["cargo"]["final"]
    check_inventory(initial)
    check_inventory(final)
    loads = []
    passed = True
    for a, b, r, spec in zip(
        initial["shipments"], final["shipments"], network["shipments"], report["contracts"], strict=True
    ):
        if (
            any(a[k] != b[k] or a[k] != r[k] or a[k] != spec[k] for k in ("origin", "destination", "item"))
            or a["batch"] != b["batch"]
            or b["batch"] != spec["batch"]
            or a["flight_limit"] != b["flight_limit"]
            or a.get("rejected", 0) > b.get("rejected", 0)
            or any(b[k] < a[k] for k in ("departures", "arrivals"))
        ):
            raise ValueError("cargo contract mismatch")
        if b["arrivals"] and b["first_arrival"] - b["first_departure"] < spec["delay"]:
            raise ValueError(f"cargo arrived before the transfer delay for {r['item']}")
        received = b["arrived"] - a["arrived"]
        required = F(r["exact_per_min"]) * report["seconds"] // (60 * b["batch"])
        deliveries = b["arrivals"] - a["arrivals"]
        complete = deliveries >= max(1, required)
        freshness = {}
        if lifetime := catalog().data["spoil_ticks"].get(r["item"]):
            if spec.get("lifetime") != lifetime:
                raise ValueError("cargo lifetime differs from prototype")
            remaining = b.get("minimum_remaining")
            if b["arrivals"] and not (remaining is not None and 0 < remaining <= lifetime - spec["delay"]):
                raise ValueError(f"invalid freshness at arrival for {r['item']}")
            origin = final["sources"][f"{r['origin']}/{r['item']}"]
            destination = final["destinations"][f"{r['destination']}/{r['item']}"]
            freshness = dict(
                minimum_arrival_freshness=remaining / lifetime if remaining else None,
                expired_at_origin=origin["expired"],
                expired_at_destination=destination["expired"],
                rejected=b["rejected"],
            )
            complete &= not (origin["expired"] or destination["expired"] or b["rejected"])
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
                **freshness,
            )
        )
    outputs = []
    if {c["id"] for c in report["cases"]} != {
        k for k, v in network["sites"].items() if v["job"] is not None
    }:
        raise ValueError("cargo verification requires all local layouts")
    for case in report["cases"]:
        site = network["sites"][case["id"]]
        if case["errors"]:
            passed = False
        surplus = site["production"].get("surplus_s", {})
        for k, required in (Counter(site["demand_s"]) + Counter(surplus)).items():
            sinks = [t for t in case["outputs"] if t["name"] == k]
            if abs(sum(t["target"] for t in sinks) - required) > 1e-7:
                raise ValueError(f"outlet target mismatch at {case['id']} for {k}")
            ok = bool(sinks) and all(t["passed"] for t in sinks)
            passed &= ok
            produced = case["flows"][k]["produced"]
            if k in catalog().fluids:
                produced = sum(t["produced"] for t in sinks)
            else:
                produced += unreported(case.get("machines", ()), k)
            profile = {}
            if "warmup" in report:
                sample = [
                    sum(values)
                    for values in zip(*(t["series"][report["warmup"] :] for t in sinks), strict=True)
                ]
                if len(sample) != report["seconds"]:
                    raise ValueError(f"missing terminal samples for {k}")
                profile = continuity(sample, required, k)
            outputs.append(
                dict(
                    surface=case["id"],
                    **profile,
                    item=k,
                    target_s=required,
                    passed=ok,
                    total=sum(t["total"] for t in sinks),
                    produced=produced,
                    **({"surplus_s": surplus[k]} if k in surplus else {}),
                    used=case["flows"][k]["used"],
                    rate_s=sum(t["rate"] for t in sinks),
                )
            )
    return dict(
        status="verified" if passed and outputs else "failed",
        outputs=outputs,
        deliveries=loads,
        mixed_inputs=receiving_flows(network, report),
    )


def verify(
    network,
    folder,
    *,
    warmup=None,
    seconds=None,
    out=None,
    job="network",
    stall=None,
    hands=None,
    surface_activity=None,
    native=False,
    orbit=None,
    clear_asteroids=False,
    strict=False,
):
    requests, issues = contracts(network)
    if not requests:
        return dict(status="local")
    if issues:
        return dict(status="planning-only", issues=issues)
    cases = []
    levels = next(iter(network["sites"].values()))["production"]["levels"]
    for name, site in network["sites"].items():
        if site["job"] is None:
            if site["demand_s"]:
                raise ValueError(f"missing terminal layout at {name}")
            continue
        catalog(surface=name)
        md, prev = replay(folder / name, name)
        actual = Counter()
        for port in md["sinks"]:
            actual[port["name"]] += port["rate"]
        expected = Counter(site["production"]["targets"]) + Counter(site["production"].get("surplus_s", {}))
        if (
            md["surface"] != name
            or prev["levels"] != levels
            or actual.keys() != expected.keys()
            or any(abs(actual[k] - v) > 1e-7 for k, v in expected.items())
        ):
            raise ValueError(f"factory does not match the network plan at {name}")
        cases.append(md)
    set_environment(cases, native=native, orbit=orbit, clear_asteroids=clear_asteroids)
    defaults = Job()
    if warmup is None:
        warmup = max(
            (
                defaults.warmup_for(decode(md["text"])["blueprint"]["entities"])
                for md in cases
                if md.get("heating")
            ),
            default=defaults.warmup_for(),
        )
    seconds = sample_duration(network, defaults.seconds) if seconds is None else seconds
    report = test(
        cases,
        warmup,
        seconds,
        levels=levels,
        job=job,
        arm_activity=bool(hands),
        surface_activity=bool(surface_activity),
        **({"stall": stall} if stall else {}),
        shipments=requests,
        strict=strict,
        activity=True,
        quiet=True,
    )
    report["contracts"] = requests
    account_transfers(report)
    report["linked"] = assess(network, report)
    if out is not None:
        write_json(out, report)
    return report["linked"] | dict(seconds=seconds, warmup=warmup, strict=strict)
