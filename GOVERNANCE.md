# Governance

GekkZero is incubated under the **GekkGo** GitHub organization as a **vendor-neutral open-source positioning standard**. Anyone — including competing map apps, fleet platforms, drone OEMs, and research labs — can adopt, embed, or contribute without vendor lock-in.

## Roles

- **Contributors:** Anyone submitting issues, `.mcap` traces, documentation, reviews, or pull requests under `Apache-2.0 OR MIT`.
- **Maintainers:** Current lead maintainer: **@faseehfawaz**. Maintainers review PRs, uphold engineering invariants (`#![no_std]`, zero-alloc, determinism, honest observability), and cut releases. As regular external contributors emerge, GekkZero intends to transition to a multi-organization Technical Steering Committee (TSC).

## Decision Process

- **Minor fixes & docs:** Single maintainer approval + green CI.
- **Wire formats, C ABI, ESKF math, and anti-spoofing thresholds:** Require an RFC update (or mini-RFC PR in `docs/`), reproducible benchmark comparison (`gekkzero bench --verify-determinism`), and explicit sign-off from at least one maintainer.
- **ODbL & licensing boundaries:** Code remains strictly `Apache-2.0 OR MIT`; no copyleft dependencies or ODbL-derived geometry may be embedded inside engine/binding crates.
