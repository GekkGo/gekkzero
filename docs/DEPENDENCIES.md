# Dependencies

What GekkZero reuses, how it is watched for vulnerabilities and how it is updated.

| Kind | Listed in | Watched by | Updated by |
| --- | --- | --- | --- |
| Rust crates | `Cargo.toml`, `Cargo.lock` | `cargo deny check advisories` on every pull request and push to `main`, GitHub dependency review, Dependabot alerts | Dependabot pull requests weekly, or `cargo update -p NAME` |
| GitHub Actions | `.github/workflows/`, pinned to commit IDs | Dependabot | Dependabot pull requests weekly |
| Rust crates of the Python bindings (PyO3, and those of the engine) | `python/Cargo.toml`, `python/Cargo.lock` | The same `cargo deny` checks in the workflow **Python**, dependency review, Dependabot alerts | Dependabot pull requests weekly |
| Python tools that build and test the bindings | `python/requirements/*.in`, with hashes in `*.txt` | Dependabot alerts | Dependabot pull requests monthly, or the command at the top of each `.in` file |
| Python (NumPy, bench tools only) | `bench/requirements.txt` | Dependabot alerts | Dependabot pull requests weekly |
| JavaScript and fonts copied into the website | [`demo/vendored.json`](../demo/vendored.json), `demo/vendor/package.json` | Dependabot alerts for npm packages; `scripts/check_vendored.py --advisories` in CI | By hand, below |
| Build tools (Rust toolchain, a C compiler, Python) | [Contributor guide](../CONTRIBUTING.md) | Their own projects | The toolchain that CI installs |

The software that hosts use, the Rust libraries, C library and WebAssembly module, contains Rust crates only. The Python package adds PyO3 and has no required Python dependency. Its wheels contain C code of zstd and LZ4, through the crates that read MCAP files. `python/THIRD-PARTY-LICENSES.txt` holds the licenses of everything compiled into them.

The three.js files were compared with the published package and are identical. The font digests record the copies in this repository; they were not compared with an upstream download.

## Acting on a finding

The lead maintainer looks at Dependabot alerts and at the CI job **Dependencies (advisories)**. That job does not block unrelated pull requests, so a failure there has to be followed up rather than ignored.

For each finding, decide whether GekkZero can reach the affected code. Update, replace or remove the component if it can. If it cannot, record why in `deny.toml` or in the alert. An exploitable vulnerability of medium severity or higher is handled within the times in [SECURITY.md](../SECURITY.md).

## Updating a copied file

1. Read the upstream release notes and licence.
2. Download the published release from the `source` in `demo/vendored.json` and copy only the listed files.
3. Record the new version and `shasum -a 256` of each file, and change `demo/vendor/package.json` for an npm package.
4. Run `python3 scripts/check_vendored.py --advisories`.
5. Run `./demo/build.sh`, serve `demo/` and check the 3D view, the drive controls and the browser console.

CI fails if a copied file differs from its record, a new file is not listed, or the npm version is raised without the file.

### three.js

The website uses `three.min.js` 0.149.0, byte for byte as published. three.js stopped shipping that file after release 0.160, so a later version needs changes to `demo/scene.js`. Update it for a reason: a relevant advisory, or a change to the 3D view.
