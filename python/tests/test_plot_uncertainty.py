"""The uncertainty plot tells its curves apart without relying on colour."""

import importlib.util
import sys
from pathlib import Path

import matplotlib
import pytest

EXAMPLE = Path(__file__).parents[1] / "examples" / "plot_uncertainty.py"


def draw(monkeypatch):
    """Runs the example without arguments and returns the figure it would show."""
    matplotlib.use("Agg")
    import matplotlib.pyplot as plt

    spec = importlib.util.spec_from_file_location("plot_uncertainty", EXAMPLE)
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    shown = []
    monkeypatch.setattr(sys, "argv", ["plot_uncertainty.py"])
    monkeypatch.setattr(plt, "show", lambda: shown.append(plt.gcf()))
    module.main()
    return shown[0]


def line_named(axes, label):
    (line,) = [line for line in axes.get_lines() if line.get_label() == label]
    return line


def marker_count(line):
    return len(range(0, len(line.get_xdata()), line.get_markevery()))


def test_route_segment_has_about_twenty_markers(monkeypatch):
    route = line_named(draw(monkeypatch).axes[0], "without GNSS")
    assert route.get_linestyle() == "--"
    assert route.get_marker() not in ("None", "", None), "route segment has no markers"
    assert 15 <= marker_count(route) <= 25, (
        f"route segment has {marker_count(route)} markers, expected about 20"
    )


def test_error_curves_have_distinct_line_styles(monkeypatch):
    error = draw(monkeypatch).axes[1]
    estimate = line_named(error, "protection level (estimate)")
    truth = line_named(error, "true error (simulation only)")
    assert estimate.get_linestyle() != truth.get_linestyle(), "error curves share a line style"
    assert truth.get_marker() not in ("None", "", None), "true error curve has no markers"
    assert 15 <= marker_count(truth) <= 25, (
        f"true error curve has {marker_count(truth)} markers, expected about 20"
    )


@pytest.mark.parametrize("label", ["protection level (estimate)", "true error (simulation only)"])
def test_error_curves_keep_their_labels(monkeypatch, label):
    assert line_named(draw(monkeypatch).axes[1], label) is not None
