"""Build the English or Chinese edition of the Typst paper with its archived data."""

import argparse
import csv
import hashlib
import json
import os
from pathlib import Path

try:
    import typst
except ModuleNotFoundError as exc:
    raise SystemExit("Install the paper dependencies in tools/paper/requirements.txt") from exc

ROOT = Path(__file__).resolve().parents[2]
PAPER = ROOT / "docs" / "paper"
OUT = ROOT / "output" / "pdf" / "factorio-blueprint-generator.pdf"
SERIF = (
    "Noto Serif SC Static",
    "Noto Serif CJK SC",
    "Source Han Serif SC",
    "Noto Serif SC",
    "Songti SC",
    "SimSun",
)


def chinese_serif(paths):
    """Select the first available serif family with Simplified Chinese coverage."""
    families = set(typst.Fonts(font_paths=paths).families())
    for family in SERIF:
        if family in families:
            return family
    raise SystemExit("Missing Simplified Chinese font. Install one of " + ", ".join(SERIF))


def check_exchange():
    figures = ROOT / "docs" / "figures"
    with (figures / "paper-six.csv").open(encoding="utf-8", newline="") as stream:
        expected = next(row["sha256"] for row in csv.DictReader(stream) if row["name"] == "compact")
    contents = (figures / "compact.txt").read_bytes().strip()
    if hashlib.sha256(contents).hexdigest() != expected:
        raise SystemExit("The Compact exchange string differs from the reported experiment")


def compile_paper(source, paths):
    check_exchange()
    english = source.name == "main-en.typ"
    paths = [PAPER / "fonts", *paths]
    available = set(typst.Fonts(font_paths=paths).families())
    if english:
        sans = next((f for f in ("Arial", "Liberation Sans", "Noto Sans") if f in available), None)
        if sans is None:
            raise SystemExit("English figures require Arial, Liberation Sans or Noto Sans")
        print(f"English math and graphics: Libertinus Math, {sans}")
        inputs = {}
    else:
        serif = chinese_serif(paths)
        print(f"Chinese font: {serif}")
        inputs = {"serif": serif}
    families = (
        ("Palatino Linotype", "TeX Gyre Pagella", "Book Antiqua")
        if english
        else ("Times New Roman", "TeX Gyre Termes", "Liberation Serif")
    )
    inputs["latin"] = next((f for f in families if f in available), "Libertinus Serif")
    print(f"Latin text: {inputs['latin']}")
    engine = typst.Compiler(
        input=source,
        root=ROOT,
        font_paths=paths,
        sys_inputs=inputs,
    )
    payload, warnings = engine.compile_with_warnings(
        timestamp=int(os.environ.get("SOURCE_DATE_EPOCH", "0"))
    )
    diagnostics = [warning.diagnostic for warning in warnings]
    if diagnostics:
        print("\n".join(diagnostics))
        raise SystemExit("Resolve Typst diagnostics before publishing the paper")
    labels = {}
    for kind, selector in [
        ("figures", "figure"),
        ("equations", "math.equation.where(block: true)"),
        ("headings", "heading"),
    ]:
        elements = json.loads(engine.query(selector))
        if kind == "headings":
            elements = [e for e in elements if e.get("numbering")]
        if any(not e.get("label") for e in elements):
            raise SystemExit(f"Unlabelled element in {kind}")
        labels[kind] = len(elements)
    citations = {v["key"] for v in json.loads(engine.query("cite"))}
    print(
        f"{labels['figures']} floats, {labels['equations']} equations, "
        f"{labels['headings']} headings, {len(citations)} references"
    )
    return payload


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--font-path", type=Path, action="append", default=[])
    parser.add_argument("--lang", choices=("zh", "en", "both"), default="zh")
    parser.add_argument("--out", type=Path, help="Output file when building a single edition")
    args = parser.parse_args()
    if args.lang == "both" and args.out:
        parser.error("--out requires a single edition")
    languages = ("zh", "en") if args.lang == "both" else (args.lang,)
    for language in languages:
        suffix = "-en" if language == "en" else ""
        source = PAPER / f"main{suffix}.typ"
        target = args.out or OUT.with_stem(OUT.stem + suffix)
        try:
            pdf = compile_paper(source, args.font_path)
        except typst.TypstError as error:
            raise SystemExit(error.diagnostic) from error
        target.parent.mkdir(parents=True, exist_ok=True)
        target.write_bytes(pdf)
        print(target)


if __name__ == "__main__":
    main()
