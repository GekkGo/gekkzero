# Releasing GekkZero

For maintainers. A version on crates.io can never be replaced. It can be yanked, and a whole crate can only be deleted
under [narrow conditions](https://crates.io/policies), so every check comes before the first upload.

You need Cargo 1.90 or later, Python 3.11 or later, and [`cargo-semver-checks`](https://crates.io/crates/cargo-semver-checks).
Words in capitals, such as `VERSION`, stand for your own values.

Five version numbers are independent of each other. A release changes only the first one:

| Version | Where |
| --- | --- |
| Software | `workspace.package.version` in `Cargo.toml` |
| C ABI | `GEKKZERO_ABI_VERSION` in `gekkzero-ffi` and `gekkzero.h` |
| Road tiles | `GGTILE_VERSION` in `gekkzero-graph` |
| Traces | the topic `gekkzero.v1.raw` in `gekkzero-replay` |
| Python package | `version` in `python/Cargo.toml`, see [Python package](#python-package) |

## Accounts and access

What a release and the project's public addresses depend on. No password, token or recovery code belongs in this
repository.

| Account | What it controls |
| --- | --- |
| The `GekkGo` organization on GitHub | The repository, issues, pull requests, releases and the workflows |
| The owners of the `gekkzero*` crates on crates.io | New versions, yanking and Trusted Publishing |
| The DNS and hosting of `zero.gekkgo.com` (Cloudflare) | The website; [a mirror](../.github/workflows/pages.yml) can be deployed to GitHub Pages |
| The Zenodo account that archives releases | The DOI records |

### If the lead maintainer cannot act

The aim is that a release is possible within a week. With the trusted publishers set up, a second administrator of the
GitHub organization, the [continuity backup](../GOVERNANCE.md#continuity), who may approve the `crates-io` environment can publish new versions of the existing crates, without
owning them on crates.io or holding any password of another person. They would:

1. Merge through a pull request as usual. An organization administrator can change who may approve or bypass, and records
   that in the pull request.
2. Run **Prepare release assets** and **Publish crates**, then create the tag, signed with their own key, and the release.

Not covered by this: yanking, adding a new crate, changing the trusted publishers, the website's DNS and the Zenodo
account. These need the access holder of the [table above](#accounts-and-access) or their recovery arrangement.

## 1. Prepare

1. Set the version in `Cargo.toml`: once in `workspace.package`, and in every `gekkzero-*` line of
   `workspace.dependencies`. Run `cargo update --workspace` so that `Cargo.lock` follows. Do the same for the
   `gekkzero-*` lines in `python/Cargo.toml`, in `python/`. Before `1.0`, a breaking change needs a new minor version,
   and all crates share one version.
2. Update `version` in `CITATION.cff` and the section of the version in `CHANGELOG.md`.
3. Compare the public API with the last release, for each library that it already had:

   ```bash
   cargo semver-checks --release-type minor --baseline-rev vLAST -p gekkzero-core
   ```

   Without `--release-type minor` it reports nothing once the version has been raised. It does not see changed return and
   parameter types, so also read the diff of the `pub fn` lines. Every break belongs in the changelog.
4. Run the [full checks](../CONTRIBUTING.md#full-checks), and look at the packages:

   ```bash
   cargo package --locked --workspace --exclude gekkzero-wasm
   python3 scripts/check_release.py --packages
   cargo publish --workspace --dry-run --locked
   tar tzf target/package/gekkzero-core-VERSION.crate
   ```

5. Go through the open pull requests and issues. A known regression is a reason to wait.
6. In the last pull request put the date into `CHANGELOG.md` and `date-released` into `CITATION.cff`. For the first
   release also replace "The crates are not on crates.io yet" and the `git` dependency below it in `README.md` with
   `cargo add gekkzero`.

After the merge, note the full commit ID of `main`. Everything below uses this commit. Wait until its CI and CodeQL runs
have succeeded. Then run **Prepare release assets** on `main` before anything else is merged: it always builds the newest
commit, and the files must come from the published one. Keep the files for [step 4](#4-create-the-github-release).

## 2. Publish on crates.io

Work in a fresh clone:

```bash
git clone https://github.com/GekkGo/gekkzero release && cd release
git checkout --detach COMMIT && git status --short   # prints nothing
```

### The first time

crates.io accepts [Trusted Publishing](https://crates.io/docs/trusted-publishing) only for a crate that already exists,
so the first upload needs a token.

1. Sign in on crates.io with GitHub and confirm your email address.
2. Check that the names are free: `cargo info NAME --registry crates-io` ends with "could not find".
3. Create a token under Account Settings, API Tokens. Let it expire after a day or two, and give it only the scope
   `publish-new` and the crate pattern `gekkzero*`. It then cannot change owners, yank, or update existing crates.
4. Run `cargo login` and paste the token at its prompt. Never put it into a command, a file of the repository or a CI
   secret.
5. Publish in this order. Each crate needs those before it:

   | | Crate | Needs |
   | --- | --- | --- |
   | 1 | `gekkzero-core` | |
   | 2 | `gekkzero-graph` | |
   | 3 | `gekkzero-anti-spoof` | core |
   | 4 | `gekkzero-fusion` | core, graph, anti-spoof |
   | 5 | `gekkzero-runtime` | core, fusion |
   | 6 | `gekkzero` | core, graph, anti-spoof, fusion, runtime |
   | 7 | `gekkzero-replay` | core, fusion |
   | 8 | `gekkzero-cli` | core, replay, fusion (tests) |
   | 9 | `gekkzero-graphc` | graph, core and fusion (tests) |

   ```bash
   cargo publish --locked -p gekkzero-core -p gekkzero-graph -p gekkzero-anti-spoof -p gekkzero-fusion -p gekkzero-runtime
   # then the others, one every ten minutes
   cargo publish --locked -p gekkzero
   ```

   crates.io lets an account create five new crates at once and then one every ten minutes, so nine crates take about 40
   minutes. Exceptions are rare. Check the [present limits](https://crates.io/docs/rate-limits) first. New versions of
   existing crates have a higher limit: 30 at once, then one a minute.
6. Run `cargo logout`, and revoke the token on crates.io. `cargo logout` alone only removes it from your computer.
7. Add owners, see below.

### Owners

This needs no token. Sign in on crates.io, open Settings on the page of each crate and use **Add Owner**:

- **A second person**, by crates.io user name. They must have signed in on crates.io before, and become an owner when they
  accept the invitation. They get full rights and can even remove you, so choose someone you trust fully.
- **A GitHub team**, as `github:GekkGo:TEAM`, if you want one. It is added at once. Its members can publish and yank, but not
  change owners or set up Trusted Publishing, so a team does not replace the second person. You must be a member of the
  team, and crates.io needs access to the organization: see
  [GitHub permissions](https://doc.rust-lang.org/cargo/reference/publishing.html#github-permissions).

To use `cargo owner --add` instead, create a separate token that expires after a day, with only the scope `change-owners`
and the pattern `gekkzero*`. Log in with it, and afterwards log out and revoke it as in step 6. Do not add that scope to the
publishing token.

### If it stops half way

Nothing is lost, and the crates that are up stay up. Do not change the commit.

- **429, too many new crates:** wait until the time in the message.
- **Timeout while waiting for the index:** the upload has usually worked. Look at `https://crates.io/crates/NAME`.
- **Go on:** `cargo publish` refuses to start if one of the given crates is already up, so name only the missing ones with
  `-p`. These are the crate that failed and those that the message lists as "not been published yet".
- **The token has expired:** revoke it and create a new one with the same scope.
- **A crate is broken:** yank the version on the website: on the crate's page under Versions, in the menu of that version.
  The publishing token cannot do it. Fix the crate on `main` and publish a new patch version of all crates. Crates that are
  already up then need a token with the scope `publish-update`. A version number cannot be used twice.
- **A token has leaked:** revoke it first, then check the versions and owners of every crate.

### Later versions

The [publish workflow](../.github/workflows/publish.yml) uploads with Trusted Publishing: GitHub proves to crates.io
which workflow is running, and nobody needs a token. Set it up once:

1. In the repository settings create the environment `crates-io`, allow only the branch `main`, and require the
   approval of the maintainers.
2. For each crate, under Settings on crates.io, add a trusted publisher: owner `GekkGo`, repository `gekkzero`,
   workflow `publish.yml`, environment `crates-io`. You must own the crate yourself, not through a team.

For a release, run **Publish crates** on `main` with the full commit ID, first without `publish`. Then run it with
`publish` and approve the environment. It skips versions that are already up, so it can be run again. It attests the
packages that it built, also when an upload stops half way.

After it has worked once, turn on "Require trusted publishing for all new versions" for each crate. It then refuses
tokens. A crate that is new in a later version needs a token for its first upload again. Do not count on the workflow
for yanking: that stays with the owners.

## 3. Check the upload

- Each crate's page shows the version, its README and `Apache-2.0 OR MIT`.
- `https://docs.rs/NAME/VERSION` has been built for every library. That can take a while.
- In an empty folder outside the repository, this works, and the digests are those of the same command in the repository
  (`cargo run --locked --release -p gekkzero-cli -- bench --verify-determinism`):

  ```bash
  cargo init --name gz_consumer
  cargo add gekkzero
  cargo build
  cargo install --locked gekkzero-cli --root ./tools
  ./tools/bin/gekkzero bench --verify-determinism
  ```

- `.cargo_vcs_info.json` in the downloaded packages names the commit.
- The attestation of each downloaded package [verifies](../SECURITY.md#crates). Do this before the release notes say so.

## 4. Create the GitHub release

Leave the repository switched **off** in Zenodo's GitHub settings. The records are made by hand, as versions of one
concept DOI ([step 5](#5-archive-and-cite-it)). With the integration on, creating a release would make a second record.

Use the attested source archive among these files, and keep GitHub's generated ones only as a convenience.

1. Take the files that **Prepare release assets** built in step 1 and [verify them](../SECURITY.md#verifying-release-assets)
   with the commit that you published.
2. Sign the tag on that commit, check the signature, and only then push it:

   ```bash
   git tag -s vVERSION -m "GekkZero VERSION" COMMIT
   git -c gpg.ssh.allowedSignersFile=.github/release-signers verify-tag vVERSION
   git push origin vVERSION
   ```

   If signing or the check fails, do not create an unsigned tag instead; see [signing keys](#signing-keys). A pushed
   release tag is never moved or deleted.

3. Create the release from the tag with those files. Name the commit, the platform of the library and the security
   advisories that apply, and link the changelog.

### Signing keys

Each person who tags releases signs with their own SSH key, made on their own machine, protected by a passphrase or a
hardware security key, and used for nothing else. Once:

1. `git config --global gpg.format ssh` and `git config --global user.signingkey ~/.ssh/KEY.pub`.
2. Add the public key on GitHub under Settings, SSH and GPG keys, as a **signing key**.
3. In a pull request, add one line to `.github/release-signers`: the email address of the tags, `namespaces="git"`,
   and the public key.

A lost key is replaced by a new one. A stolen key is removed from GitHub, and its line gets
`valid-before="YYYYMMDD"` with the date of the theft, so that older tags still verify. Say so in a security advisory.

## 5. Archive and cite it

Zenodo gives two DOIs. The **version DOI** always means this one version: use it in papers, together with the commit ID.
The **concept DOI**, [10.5281/zenodo.25706159](https://doi.org/10.5281/zenodo.25706159), always leads to the newest
version: use it in `README.md`.

1. Sign in on [Zenodo](https://zenodo.org), open the newest version of that record and choose **New version**. Do not
   start a new upload: it would get another concept DOI.
2. Replace the files with the attested source archive of this release. Set the version and the publication date, check
   the names and both licenses, and publish. A published file cannot be replaced.
3. In a pull request, set `doi:` in `CITATION.cff` to the new version DOI, and update the version and DOI in
   `README.md` and on the website. The archived copy cannot contain its own DOI: remove `doi:` when you prepare the
   next version.
4. Deploy the website and check that it shows the new version.

## Python package

`python/` is published on [PyPI](https://pypi.org) by [its own workflow](../.github/workflows/python-release.yml). A file
on PyPI can never be replaced, and a version number is used up even if the version is deleted.

Its version does not follow the engine's, so that a fix of the bindings needs no release of the crates. Before `1.0`, a
breaking change of the Python interface needs a new minor version. So does a new engine that changes results.

Once, before the first release:

1. In the repository settings create the environments `testpypi` and `pypi`. Allow only the branch `main`, and require
   the approval of the maintainers.
2. On [test.pypi.org](https://test.pypi.org/manage/account/publishing/) and
   [pypi.org](https://pypi.org/manage/account/publishing/), which have separate accounts, add a pending publisher: project
   `gekkzero`, owner `GekkGo`, repository `gekkzero`, workflow `python-release.yml`, and the environment `testpypi` or
   `pypi`. This does not reserve the name.

For each release:

1. Release the engine first if the package needs changes of it. Then set `package.metadata.engine-release` in
   `python/Cargo.toml` to the version and to the commit of its signed tag (`git rev-parse vENGINE^{commit}`). The
   workflow refuses to publish without this. Changes of the engine since that release are not in the package.
2. In a pull request set the version in `python/Cargo.toml`, run `cargo update --workspace` in `python/`, and put the date
   and the engine into `python/CHANGELOG.md`. `python/README.md` becomes the page on PyPI: its section on installation has
   to be right for the moment after the release. `python3 scripts/check_python_release.py --version VERSION` finds what is
   missing.
3. Run **Publish Python package** on `main` with the full commit ID and the version, first without `publish`.
   Merge nothing until both runs are done: the commit has to be the newest one of `main`.

   The engine in the package is not taken from that commit. It is built from the engine's release, so `main` may
   have moved on. [`prepare_python_release.py`](../scripts/prepare_python_release.py) puts the sources together:
   `python/` from the commit on `main`, and every other file from the commit of the tag `vENGINE`. It compares each
   file with Git. The workflow also checks the signature of the tag. To look at the same sources yourself:

   ```bash
   git fetch origin --tags
   git -c gpg.ssh.allowedSignersFile=.github/release-signers verify-tag vENGINE
   python3 scripts/prepare_python_release.py ../gekkzero-python-source
   ```

4. Run it again with `publish`. Approve `testpypi`, then try that package in an empty folder:

   ```bash
   python3 -m venv try && try/bin/python -m pip install --index-url https://test.pypi.org/simple/ gekkzero==VERSION
   try/bin/python -c "import gekkzero; print(gekkzero.__version__, gekkzero.ENGINE_COMMIT, gekkzero.simulate())"
   ```

   Approve `pypi` in the same run if this works, and reject it if not. The approval can wait for up to 30 days. The job
   compares the SHA-256 of every file with TestPyPI, and uploads only if both have exactly the same files. Nothing is
   built between the two. A second run would build other files, so TestPyPI refuses them: after a rejected version,
   raise the version number.
5. If a job stops half way through an upload, use **Re-run failed jobs** on the same run. It uploads the same files
   again, and PyPI accepts a file that is already there with the same content. Do not start a new run, which would build
   other files.
6. Sign and push the tag `python-vVERSION` on that commit, as for the [crates](#4-create-the-github-release). No workflow
   reacts to it.

If a version is broken, yank it on PyPI under Manage, Releases: `pip` then installs it only for those who ask for exactly
this version. Do not delete it. Publish a fixed version with a new number.

## CLI container

The [CLI container workflow](../.github/workflows/cli-container.yml) runs from reviewed `main`. It builds the
Rust CLI from the source of the signed `v0.3.1` tag and checks that the tag points to the commit pinned in the
workflow. The Dockerfile and verification scripts come from `main` so they can support a release that predates
the container workflow. Python tags do not trigger it. The only publication tag is
`ghcr.io/gekkgo/gekkzero:0.3.1`.

1. Dispatch **CLI container** on `main` with **publish** off. Review the signed-tag check, both Linux smoke
   tests, the scan logs and the resulting OCI index digest in the workflow summary. Download the
   `gekkzero-cli-oci` artifact to inspect the image and SBOMs without publishing.
2. Before the first publication, create the `ghcr` environment in **Settings → Environments**. Restrict
   deployments to the `main` branch, add required reviewers, and disable administrator bypass. Enable
   **Prevent self-review** when a second maintainer is available to approve. Set the environment variable
   `GHCR_PUBLISH_ENABLED` to `true` **on that environment** after configuring the protections. GitHub can
   create an unprotected environment when a workflow references it, so the workflow checks this variable.
   Leave publishing disabled if the repository's GitHub plan does not support these protections.
3. Confirm the organization permits publishing to GitHub Packages. For an existing package, confirm that
   `GekkGo/gekkzero` has Actions write access to it. The job authenticates with its scoped `GITHUB_TOKEN`.
4. Dispatch again on reviewed `main` with **publish** on. A required reviewer checks the build results in
   this run before approving the `ghcr` deployment. The publish job copies the same tested archive and
   checks the remote index digest. An existing version tag with a different digest stops the job. If
   attestation fails after upload, rerun the failed job in the same run so it can use the same tested
   archive. Restrict package write access to keep version tags stable.
5. For a first release, check the package's visibility in GitHub Packages and set it public when approved.
   The workflow cannot change visibility. Verify the package index and its build provenance against the
   digest recorded in the build job:

   ```bash
   image=ghcr.io/gekkgo/gekkzero
   workflow=GekkGo/gekkzero/.github/workflows/cli-container.yml
   docker buildx imagetools inspect "$image:0.3.1"
   gh attestation verify "oci://$image@sha256:INDEX_DIGEST" --repo GekkGo/gekkzero \
     --signer-workflow "$workflow" --source-ref refs/heads/main
   gh attestation verify "oci://$image@sha256:PLATFORM_DIGEST" --repo GekkGo/gekkzero \
     --signer-workflow "$workflow" --source-ref refs/heads/main --predicate-type https://cyclonedx.org/bom
   ```

   Replace `INDEX_DIGEST` with the published index digest's hex value. Verify the SBOM once for each of the
   platform digests shown by `imagetools inspect`. The index also carries a signed Rust workspace SBOM, which
   includes lockfile dependencies used elsewhere in the workspace.

The image runs as non-root on Linux amd64 and arm64. Smoke tests check the version, default help,
determinism benchmark and replay of a synthetic MCAP trace. Trivy checks the image on each architecture and
the signed release's Rust lockfile for fixable high and critical vulnerabilities. Its database changes over
time, and detections depend on its package coverage and available advisories. Image attestations are created
only in the publish job. A public GitHub Packages installation requires the package visibility to be public
and a Linux-compatible container runtime.
