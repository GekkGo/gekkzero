"""Optional conversions to NumPy and pandas."""

from typing import TYPE_CHECKING, Any

from ._enums import IntegrityState, NavMode
from ._native import Solutions

if TYPE_CHECKING:
    import numpy
    import pandas


def to_numpy(solutions: Solutions) -> "dict[str, numpy.ndarray[Any, Any]]":
    try:
        import numpy
    except ImportError as e:
        raise ImportError("this needs NumPy: pip install 'gekkzero[numpy]'") from e
    return {
        name: numpy.frombuffer(solutions._column_bytes(name), dtype=numpy.dtype(code))
        for name, code in solutions._columns()
    }


def to_dataframe(solutions: Solutions) -> "pandas.DataFrame":
    try:
        import pandas
    except ImportError as e:
        raise ImportError("this needs pandas: pip install 'gekkzero[pandas]'") from e
    columns: dict[str, Any] = dict(to_numpy(solutions))
    for name, states in (("integrity", IntegrityState), ("nav_mode", NavMode)):
        names = [state.name for state in states]
        columns[name] = pandas.Categorical.from_codes(columns[name].astype("int8"), categories=names)
    return pandas.DataFrame(columns)
