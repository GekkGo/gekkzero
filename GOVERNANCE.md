# Governance

GekkZero is incubated under the **GekkGo** GitHub organization as a **vendor-neutral open-source positioning standard**. Anyone, including competing map apps, fleet platforms, drone OEMs and research labs, can adopt, embed or contribute without vendor lock-in.

GekkZero is led by one maintainer. This document says how decisions are made today and what would change that.

## Roles

| Role | Held by | Responsibilities |
| --- | --- | --- |
| Contributor | Anyone who opens an issue, a discussion, a trace, a review or a pull request | Follow the [contributor guide](CONTRIBUTING.md) and the [code of conduct](CODE_OF_CONDUCT.md) |
| Lead maintainer | [@faseehfawaz](https://github.com/faseehfawaz), the original developer | Final say on technical and project decisions; review and merge pull requests; keep the [engineering rules](CONTRIBUTING.md#core-engineering-rules); triage issues; maintain the roadmap |
| Release manager | The lead maintainer | Follow [docs/RELEASING.md](docs/RELEASING.md); publish crates and GitHub releases; keep the changelog and citation data |
| Continuity backup | [@whtisusername](https://github.com/whtisusername) | If the lead maintainer cannot act: create and close issues, accept pull requests and release new versions, as described under [Continuity](#continuity) |
| Security contact | The lead maintainer | Receive and handle reports as described in [SECURITY.md](SECURITY.md) |
| Code of conduct contact | The project maintainers, at dev@gekkgo.com | Handle reports under the [code of conduct](CODE_OF_CONDUCT.md) |
| Organization administrator | [@faseehfawaz](https://github.com/faseehfawaz) and [@whtisusername](https://github.com/whtisusername) | Administer the GekkGo organization and repository settings. An administrator may review and approve pull requests. This role alone does not make someone a maintainer of the engine or a release manager |

Changes to this table are made by pull request. Nobody is listed for a duty they have not agreed to.

## How decisions are made

Discussion happens in public: in [issues](https://github.com/GekkGo/gekkzero/issues), [pull requests](https://github.com/GekkGo/gekkzero/pulls) and [discussions](https://github.com/GekkGo/gekkzero/discussions). Security reports are the exception. The maintainers look for agreement. Where there is none, the lead maintainer decides and says why on the issue or pull request.

| Change | What it needs |
| --- | --- |
| Documentation and small fixes | A pull request, the required checks and an approval |
| Wire formats, C ABI, filter mathematics and integrity thresholds | Also an update of [RFC-0001](docs/RFC-0001.md) or a short design note in `docs/`, a reproducible benchmark comparison (`gekkzero bench --verify-determinism`) and the sign-off of a maintainer |
| Licensing and data boundaries | Code stays `Apache-2.0 OR MIT`. No copyleft dependency and no ODbL-derived geometry goes into engine or binding crates |
| Governance, security policy and roadmap | A pull request that stays open long enough for comments, decided by the lead maintainer |

## Review and merging

The repository rules require every change to `main` to go through a pull request with passing checks. Nobody can bypass the checks, push directly or rewrite history through these rules. They also require an approval from someone other than the person who pushed last.

**Maintainer exception.** The `gekkzero-lead` team, whose only member is the lead maintainer, may merge a pull request without that approval. It exists because the project has one maintainer. It applies only through a pull request and does not skip the required checks. When it is used for a change to the engine, the C ABI, a file format, a workflow or the release process, the lead maintainer notes this on the pull request.

**Security-sensitive changes** are changes to parsers of untrusted input, the FFI and WebAssembly boundaries, integrity detection, CI workflows, dependencies and releases. Their pull requests say what could go wrong and how it was tested. A second reviewer is asked when one is available. Fixes for private reports follow [SECURITY.md](SECURITY.md).

## Disputes

1. Raise the disagreement on the issue or pull request where it arose, with the evidence: a test, a trace, a benchmark or a reference.
2. If it stays open, ask for a decision there. The lead maintainer answers with the decision and the reason.
3. A decision can be reopened with new evidence.

Complaints about behaviour go to dev@gekkgo.com, not to a public thread.

## Becoming a maintainer

There is no fixed number of contributions. The lead maintainer may invite a contributor who has, over some months, made sound changes, reviewed others' work with care and shown that they understand the engineering rules. The invitation names the duties. A role is added to the table only after the person accepts it. As more maintainers from different organizations join, the project intends to move to a multi-organization Technical Steering Committee, and this document will be rewritten for it.

A maintainer who steps down, or who has been inactive for six months and does not answer a message, is moved off the table by pull request, and their access is removed.

## Continuity

The project can go on without the lead maintainer. The continuity backup is an owner of the GekkGo organization and can do the following without any password, token or key of another person. If the lead maintainer cannot be reached for seven days, or says they cannot act, the backup may:

1. Handle issues and pull requests with the access they already have.
2. Add themselves to the `gekkzero-lead` team, to merge under the [maintainer exception](#review-and-merging), and to the reviewers of the release environments, to approve a release.
3. Release as described in [docs/RELEASING.md](docs/RELEASING.md). Crates are published with Trusted Publishing, and the backup signs the tag with their own [signing key](docs/RELEASING.md#signing-keys).

Each of these steps is recorded on a pull request or an issue.

A change of lead maintainer is announced in a pull request that updates this file, `.github/CODEOWNERS` and the security contact. The outgoing maintainer, or whoever holds recovery access, hands over the accounts listed under [accounts and access](docs/RELEASING.md#accounts-and-access) in the release guide. The license lets anyone fork the project at any time.
