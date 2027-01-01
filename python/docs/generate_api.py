"""Write docs/api.md from the docstrings of the installed package.

    python docs/generate_api.py            # write it
    python docs/generate_api.py --check    # fail if it is out of date

tests/test_documentation.py runs the check, so that the page cannot fall behind the code.
"""

import dataclasses
import enum
import inspect
import re
import sys
from pathlib import Path

import gekkzero
from gekkzero import recordings

PAGE = Path(__file__).with_name("api.md")

SECTIONS = {
    "Start here": ["simulate", "replay", "Engine"],
    "Recordings": ["read_events", "write_mcap", "integrity_changes", "ReplayResult", "IntegrityChange", "TraceError"],  # noqa: E501
    "Measurements": ["ImuSample", "GnssFix", "BaroSample", "MagSample", "SpeedSample", "CoarseAnchor", "RawGnssSummary", "Events"],  # noqa: E501
    "Results": ["Solution", "Solutions", "SimulationResult", "ScenarioScore", "GroundTruthPoint"],
    "States": ["IntegrityState", "NavMode", "CapabilityTier", "FaultReason", "ContextFlag"],
    "gekkzero.recordings (provisional)": ["read_app_recording", "AppRecording"],
}  # fmt: skip

INTRO = """# API reference

This page is generated from the docstrings by `docs/generate_api.py`. Start with the
[README](../README.md) for units, frames and the meaning of the results.

Constants: `gekkzero.__version__` (of the package), `gekkzero.ENGINE_VERSION`, `gekkzero.ENGINE_COMMIT`
(None for a build from the source distribution) and `gekkzero.SCENARIOS` (short and long names of the
simulated drives). `gekkzero.Event` is any of the classes under Measurements.
"""


def signature(value):
    try:
        text = str(inspect.signature(value))
    except (TypeError, ValueError):
        return "()"
    # Quoted return types and private module names only make the line harder to read.
    text = re.sub(r"-> '([^']*)'$", r"-> \1", text)
    return re.sub(r"gekkzero\._\w+\.", "", text).replace("collections.abc.", "")


def doc(value):
    text = inspect.getdoc(value) or ""
    # Sphinx roles mean nothing in Markdown.
    for role in (":func:", ":meth:", ":class:"):
        text = text.replace(role, "")
    return text


def block(text):
    return f"```text\n{text}\n```\n" if text else ""


def members(cls):
    own = [c for c in cls.__mro__ if c.__module__.startswith("gekkzero")]
    names = dict.fromkeys(name for c in reversed(own) for name in vars(c) if not name.startswith("_"))
    # Compiled classes list their members in a different order each time.
    for name in sorted(names):
        value = inspect.getattr_static(cls, name)
        if callable(getattr(cls, name, None)) and not isinstance(value, property):
            yield name, f"{name}{signature(getattr(cls, name))}", doc(getattr(cls, name))
        else:
            yield name, name, doc(value) if hasattr(value, "__get__") else ""


def entry(name):
    value = getattr(gekkzero, name, None) or getattr(recordings, name)
    if not inspect.isclass(value):
        return f"### `{name}{signature(value)}`\n\n{block(doc(value))}"
    text = f"### `{name}`\n\n"
    if issubclass(value, enum.Enum):
        rows = "".join(f"| `{member.name}` | {member.value} |\n" for member in value)
        return text + block(doc(value)) + f"\n| Member | Value |\n| --- | --- |\n{rows}"
    if name not in ("Solution", "Solutions", "SimulationResult", "ScenarioScore", "GroundTruthPoint",
                    "ReplayResult", "IntegrityChange", "AppRecording", "TraceError"):  # fmt: skip
        made = value.__new__ if name == "Engine" else value
        text += f"`{name}{signature(made)}`\n\n".replace("(cls, ", "(")
    text += block(doc(value))
    if name == "Engine":
        text += "\n" + block(doc(value.__new__))
    if issubclass(value, BaseException):
        return text
    if dataclasses.is_dataclass(value):
        fields = ", ".join(f"`{f.name}`" for f in dataclasses.fields(value))
        text += f"\nFields: {fields}.\n"
    rows, long = [], []
    for member, label, about in members(value):
        if dataclasses.is_dataclass(value) and member in value.__dataclass_fields__:
            continue
        if ":param " in about:
            long.append(f"#### `{name}.{label}`\n\n{block(about)}")
        else:
            rows.append(f"- `{label}`" + (f": {' '.join(about.split())}" if about else ""))
    if rows:
        text += "\n" + "\n".join(rows) + "\n"
    return text + ("\n" + "\n".join(long) if long else "")


def page():
    parts = [INTRO]
    for title, names in SECTIONS.items():
        parts.append(f"## {title}\n")
        parts.extend(entry(name) for name in names)
    return "\n".join(parts)


def main():
    listed = {name for names in SECTIONS.values() for name in names}
    public = {n for n in gekkzero.__all__ if not n.startswith("__") and n not in ("Event", "SCENARIOS")}
    missing = {n for n in public if not n.startswith("ENGINE_")} - listed
    if missing:
        sys.exit(f"not on the page: {sorted(missing)}")
    if "--check" in sys.argv:
        if PAGE.read_text("utf-8") != page():
            sys.exit("docs/api.md is out of date: run python docs/generate_api.py")
    else:
        PAGE.write_text(page(), "utf-8", newline="\n")


if __name__ == "__main__":
    main()
