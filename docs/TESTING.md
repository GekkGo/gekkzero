# Tests and coverage

## Suites

| What | Where | Run |
| --- | --- | --- |
| Engine, graph, replay, CLI, C ABI and WebAssembly exports | `crates/*` | `cargo test` commands of [full checks](../CONTRIBUTING.md#full-checks) |
| Browser demo | `tests/web/` | `./demo/build.sh && node --test tests/web/*.test.js` |
| UrbanNav and Smartphone Decimeter tools | `bench/*/test_*.py` | `python3 -m unittest discover -s bench/urbannav`, `-s bench/gsdc` |
| Python bindings | `python/tests/` | `python -m pytest` in `python/`, see [Python bindings](../CONTRIBUTING.md#python-bindings) |
| Release, dependency and coverage tools | `scripts/`, `tools/coverage/` | `python3 -m unittest discover -s scripts`, `-s tools/coverage` |

The Python tests need the packages of `bench/requirements.txt`. All test data is invented or generated.

The demo tests run the real engine and the real scripts against a small stand-in for the browser. They check what the
page says and does, not how it looks: layout, styles and WebGL output are still checked by eye.

## Regression tests

A fix comes with a test that fails without it, and the pull request says what failed. Name the defect in a comment on
the test when its name does not say it.

## Coverage

`tools/coverage/run.sh` measures all three parts and writes the reports to `target/coverage/`. The
[coverage workflow](../.github/workflows/coverage.yml) runs it for every pull request. It is not a required check.

The coverage badge in the README comes from [Codecov](https://codecov.io/gh/GekkGo/gekkzero), which receives the Rust and
Python results of `main`. It shows line coverage, without the demo JavaScript, so it differs from the statement numbers here.

It needs Rust with the `wasm32-unknown-unknown` target and the `llvm-tools-preview` component, `cargo-llvm-cov`,
`cargo-nextest`, Node.js 22 or later, and the Python packages of `bench/requirements.txt` and
`tools/coverage/requirements.txt`. `tools/coverage/run.sh python` runs one part.

### What counts as a statement

| Language | Statement | Covered when | Measured with |
| --- | --- | --- | --- |
| Rust | A `syn::Stmt` in a function, without items | The LLVM code region at its start, or else around it, ran. A statement without any region holds no code and is left out | `cargo llvm-cov` and `tools/coverage/statement-counter` |
| Python | A statement as coverage.py counts it | It ran | coverage.py |
| JavaScript | An ESTree statement or variable declaration, without blocks, empty statements and declarations of functions and classes | The V8 block around its start ran | `tests/web/statements.js`, with the parser that Node ships |

Line coverage is a different number: one line can hold several statements and one statement several lines.

### Scope

| | |
| --- | --- |
| Counted | `crates/*/src`, `bench/*.py`, `scripts/*.py`, `tools/coverage/*.py`, `demo/*.js` |
| Not counted: tests | `#[test]` and `#[cfg(test)]` code, `tests/`, `test_*.py`, `bench/urbannav/synthetic.py` |
| Not counted: not our code | dependencies and `demo/vendor/` |
| Not counted: not measured | `python/`, examples, the statement counter itself, shell scripts, the C sample and header, HTML and CSS |

Rust statements inside macro invocations are not seen, and branches inside one statement do not count separately.
Features are those of the tests: the default ones, plus `-p gekkzero --all-features`. Code for targets without `std` is
built by CI but not measured.
