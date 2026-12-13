"""Pack verified exchange strings into an ordered blueprint book."""

from hashlib import sha256
from pathlib import Path

from fbg.board import VERSION, decode, encode
from fbg.reports.audit import audited
from fbg.runtime import Lab, digest, write_json


def create(folders, label):
    if not folders or not label:
        raise ValueError("blueprint book requires at least one design and a label")
    entries = []
    specs = []
    hashes = set()
    for index, p in enumerate(map(Path, folders)):
        candidate = audited(p)
        if candidate["sha256"] in hashes:
            raise ValueError(f"duplicate blueprint {p.name}")
        hashes.add(candidate["sha256"])
        m = candidate["metrics"]
        blueprint = decode((p / "blueprint.txt").read_text(encoding="utf-8"))["blueprint"]
        title = f"{p.name} · {m['depth']}×{m['interface_width']} · {m['arms']} arms"
        blueprint["label"] = title
        entries.append(dict(index=index, blueprint=blueprint))
        specs.append(
            dict(source=p.name, label=title, sha256=candidate["sha256"], counts=m["frame"]["counts"])
        )
    book = dict(
        item="blueprint-book",
        label=label,
        active_index=0,
        version=VERSION,
        icons=entries[0]["blueprint"].get("icons", []),
        blueprints=entries,
    )
    return encode({"blueprint_book": book}), specs


def package(folders, dest, label="Factorio Blueprint Generator", verify=True, job="book"):
    text, specs = create(folders, label)
    summary = dict(
        label=label, sha256=sha256(text.encode("ascii")).hexdigest(), entries=specs, verified=False
    )
    if verify:
        control = Path(__file__).with_suffix(".lua")
        result = Lab(job).benchmark(control.read_text(encoding="utf-8"), dict(text=text, entries=specs), 3)
        if result["entries"] != len(specs):
            raise ValueError("incorrect blueprint book inventory")
        summary.update(version=result["version"], control_sha256=digest(control), verified=True)
    dest = Path(dest)
    dest.parent.mkdir(parents=True, exist_ok=True)
    metadata = dest.with_suffix(".json")
    if metadata == dest:
        raise ValueError("book output must be an exchange string file")
    dest.write_text(text, encoding="ascii")
    write_json(metadata, summary)
    return summary
