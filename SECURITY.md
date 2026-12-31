# Security Policy

## Supported Versions

| Version | Status |
| --- | --- |
| `main` | Active development. Security fixes land here first. |
| [Latest stable release](https://github.com/GekkGo/gekkzero/releases/latest) | Use this version when reporting a release issue. Include the exact tag and target. |

Report issues affecting older releases too. Include whether you can reproduce the issue on the latest release. This project does not promise backports to every older release.

## Reporting a Vulnerability

Please **do not** open a public GitHub issue for suspected security vulnerabilities (including memory-safety bugs in `gekkzero-ffi` / `gekkzero-wasm`, untrusted archive/MCAP DoS issues, or cryptographic/spoof-bypass findings).

Instead, use [GitHub Private Vulnerability Reporting](https://github.com/GekkGo/gekkzero/security/advisories/new) (`Security → Advisories → Report a vulnerability`) or email **dev@gekkgo.com** with:

- Affected crate, commit SHA, and target (`x86_64`, `aarch64`, `wasm32`)
- Minimal reproduction trace, `.ggtile`, `.mcap`, or C/Rust harness
- Expected vs. actual integrity state or safety impact

We aim to acknowledge reports within **3 business days** and publish a coordinated fix once verified.

## How a report is handled

The lead maintainer is the security contact (see [governance](GOVERNANCE.md#roles)).

1. **Acknowledge.** Confirm that the report arrived, normally within 3 business days.
2. **Triage.** Reproduce it, decide whether it is a vulnerability in the [scope](#security-scope--honest-threat-model) below, and tell the reporter the result, normally within 14 days of the report. If it is not a vulnerability, say why. An ordinary bug moves to a public issue if the reporter agrees.
3. **Rate.** Judge the severity (low, medium, high or critical) from what an attacker controls, what they gain and how likely a host is to be exposed. A CVSS vector is recorded in the advisory when it helps.
4. **Fix privately.** Work in a draft [GitHub security advisory](https://docs.github.com/en/code-security/security-advisories) and its private fork, with a regression test. The reporter is invited to check the fix.
5. **Release.** Publish a new version of the affected crates as described in the [release guide](docs/RELEASING.md), and yank versions that should no longer be used. Publicly known vulnerabilities of medium severity or higher are to be fixed within 60 days, critical ones as fast as possible.
6. **Disclose.** Publish the advisory with the affected and fixed versions and any workaround, request a CVE through GitHub where one is warranted, submit the crate advisory to [RustSec](https://rustsec.org/contributing.html), and name it in the changelog and release notes. The date is agreed with the reporter.
7. **Credit.** The advisory and the changelog credit the reporter, unless they ask not to be named.

Report contents stay private until disclosure. Nobody is asked to share more than is needed to fix the problem.

**No answer?** If there is no acknowledgement after 14 days, email dev@gekkgo.com again and open a public issue that only asks a maintainer to get in touch, without any detail of the problem.

## Verifying release assets

The manual [release preparation workflow](.github/workflows/release-assets.yml) builds the Linux x86-64 static library, C header, WebAssembly module and a source archive from the selected revision of `main`. A separate job creates signed GitHub build attestations. The workflow does not publish a release.

An attestation is a signature made through [Sigstore](https://www.sigstore.dev): a certificate is issued for one run of the workflow, its private key exists only during that run, and the signature is recorded in a public log. There is no long-lived key to obtain or to lose; `gh attestation verify` fetches the public trust roots itself and checks which workflow and commit signed.

For releases that announce attestations (v0.3.0 is the first with them, without a source archive), verify the files from the same directory using GitHub CLI. Set `RELEASE_COMMIT` to the full reviewed commit ID for the release before running these commands. Existing v0.2.0 assets predate this workflow.

```bash
(
  set -eu
  for asset in gekkzero.h libgekkzero_ffi.a gekkzero_wasm.wasm SHA256SUMS.txt $(ls gekkzero-*-source.tar.gz 2>/dev/null); do
    gh attestation verify "$asset" --repo GekkGo/gekkzero \
      --signer-workflow GekkGo/gekkzero/.github/workflows/release-assets.yml \
      --source-digest "${RELEASE_COMMIT:?Set the reviewed release commit}" \
      --deny-self-hosted-runners
  done
  shasum -a 256 -c SHA256SUMS.txt
)
```

If verification fails, stop and check the release notes and commit. A checksum alone cannot establish who built a file.

The source archives that GitHub generates for every tag ("Source code") are not attested. Take the attested source archive, or check the signed tag.

### Crates

Crates published by the [publish workflow](.github/workflows/publish.yml) are attested too. Download a `.crate` file from `https://static.crates.io/crates/NAME/NAME-VERSION.crate` and run:

```bash
gh attestation verify NAME-VERSION.crate --repo GekkGo/gekkzero \
  --signer-workflow GekkGo/gekkzero/.github/workflows/publish.yml \
  --source-digest RELEASE_COMMIT \
  --deny-self-hosted-runners
```

Versions up to 0.3.0 were uploaded by hand and have no attestation.

### Signed tags

The tags of v0.3.0 and earlier releases are not signed. From the first release whose notes announce a signed tag, the public keys of the people who may sign are listed in `.github/release-signers`, and the same keys are shown on their GitHub profiles (`https://api.github.com/users/USER/ssh_signing_keys`). Compare the two before you trust a key, then:

```bash
git config gpg.ssh.allowedSignersFile .github/release-signers
git verify-tag vVERSION
```

A good signature names one of the listed signers. The private keys stay on the signers' own machines and are never stored on GitHub, crates.io or the website.

## Security Scope & Honest Threat Model

What the software is meant to guarantee, the trust boundaries and the evidence are in the [assurance case](docs/ASSURANCE.md).

- **In scope:** UB/memory safety at the C11 FFI or WASM boundary, integer overflows/OOB parsing in `gekkzero-graph` / `gekkzero-replay`, anti-spoofing bypasses on `RawGnss`/`MultiAntOrOsnma` inputs, and denial-of-service on untrusted inputs.
- **Out of scope / known limitations:** Single-antenna consumer phones cannot cryptographically defeat matched-power multi-constellation cold-start spoofing (especially on `PvtOnly` platforms like iOS). Workspace `[profile.release]` builds default to `panic = "abort"`; host callers needing `catch_unwind` containment must compile `gekkzero-ffi` with `panic = "unwind"`. `gekkzero-graphc` emits an unkeyed BLAKE3 content digest (`digest_algo = 1`) stored in the archive. It detects corruption, and detects tampering only when compared with a digest from a trusted source; legacy FNV1a-256 archives (`digest_algo = 0`) only detect accidental corruption.
