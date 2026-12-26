# Security Policy

## Supported Versions

| Version | Status |
| --- | --- |
| `0.1.x` (`main`) | Active development — security fixes land directly on `main` |

## Reporting a Vulnerability

Please **do not** open a public GitHub issue for suspected security vulnerabilities (including memory-safety bugs in `gekkzero-ffi` / `gekkzero-wasm`, untrusted archive/MCAP DoS issues, or cryptographic/spoof-bypass findings).

Instead, use **GitHub Private Vulnerability Reporting** (`Security → Advisories → Report a vulnerability`) or email **dev@gekkgo.com** with:

- Affected crate, commit SHA, and target (`x86_64`, `aarch64`, `wasm32`)
- Minimal reproduction trace, `.ggtile`, `.mcap`, or C/Rust harness
- Expected vs. actual integrity state or safety impact

We aim to acknowledge reports within **3 business days** and publish a coordinated fix once verified.

## Security Scope & Honest Threat Model

- **In scope:** UB/memory safety at the C11 FFI or WASM boundary, integer overflows/OOB parsing in `gekkzero-graph` / `gekkzero-replay`, anti-spoofing bypasses on `RawGnss`/`MultiAntOrOsnma` inputs, and denial-of-service on untrusted inputs.
- **Out of scope / known limitations:** Single-antenna consumer phones cannot cryptographically defeat matched-power multi-constellation cold-start spoofing (especially on `PvtOnly` platforms like iOS). Workspace `[profile.release]` builds default to `panic = "abort"`; host callers needing `catch_unwind` containment must compile `gekkzero-ffi` with `panic = "unwind"`. `gekkzero-graphc` emits a BLAKE3 content digest (`digest_algo = 1`) that detects archive corruption and tampering; legacy FNV1a-256 archives (`digest_algo = 0`) only detect accidental corruption.
