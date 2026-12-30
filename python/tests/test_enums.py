"""The names and values are those of the Rust sources."""

import re

import pytest
from conftest import ROOT

from gekkzero import SCENARIOS, CapabilityTier, ContextFlag, FaultReason, IntegrityState, NavMode, _native


@pytest.fixture(scope="module")
def types():
    path = ROOT / "crates/gekkzero-core/src/types.rs"
    if not path.exists():
        pytest.skip("needs a checkout of the repository")
    return path.read_text("utf-8")


@pytest.mark.parametrize("enum", [IntegrityState, NavMode, CapabilityTier])
def test_states(types, enum):
    body = types.split(f"pub enum {enum.__name__} {{")[1].split("\n}")[0]
    rust = {name: int(value) for name, value in re.findall(r"^    (\w+) = (\d+),", body, re.M)}
    python = {m.name.replace("_", "").lower(): m.value for m in enum}
    assert python == {name.lower(): value for name, value in rust.items()}


@pytest.mark.parametrize(("enum", "module"), [(FaultReason, "fault_reasons"), (ContextFlag, "context_flags")])
def test_flags(types, enum, module):
    body = types.split(f"pub mod {module} {{")[1].split("\n}")[0]
    rust = {name: 1 << int(shift) for name, shift in re.findall(r"const (\w+): \w+ = 1 << (\d+);", body)}
    assert {m.name: m.value for m in enum} == rust


def test_scenarios():
    assert sorted(SCENARIOS.values()) == sorted(_native.scenario_names())


def test_unknown_bits_are_kept():
    flags = FaultReason(1 << 40 | FaultReason.NIS_POS_GATE)
    assert int(flags) == 1 << 40 | 1 << 11
    assert FaultReason.NIS_POS_GATE in flags
    assert str(flags) == f"NIS_POS_GATE|{1 << 40}"


def test_text():
    assert str(IntegrityState.NOMINAL) == f"{IntegrityState.NOMINAL}" == "NOMINAL"
    assert f"{IntegrityState.NOMINAL:>9}|{FaultReason.OSNMA_FAIL:<11}|" == "  NOMINAL|OSNMA_FAIL |"
    assert str(FaultReason(0)) == "0"
    assert IntegrityState.NOMINAL == 1
