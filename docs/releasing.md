# Release Brago to crates.io

Users install the CLI and web UI with `cargo install brago`. The other three crates implement the CLI. Their Rust APIs are unstable and may change in any release.

All four crates inherit the version in [Cargo.toml](../Cargo.toml). Each internal dependency requires that exact version. The [release workflow](../.github/workflows/release.yml) publishes all four crates when you push a matching Git tag.

## Trusted Publishing setup

All four crates already trust the release workflow. For a routine release, skip to [Prepare a release](#prepare-a-release).

If the repository, workflow filename, or environment changes, update **Settings → Trusted Publishing** for [brago](https://crates.io/crates/brago), [brago-core](https://crates.io/crates/brago-core), [brago-mcp](https://crates.io/crates/brago-mcp), and [brago-server](https://crates.io/crates/brago-server). The current settings are below.

| Field | Value |
| --- | --- |
| Repository owner | `LiXuanqi` |
| Repository name | `brago` |
| Workflow filename | `release.yml` |
| Environment | `crates-io` |

Only the publish job requests an identity token. The [crates.io authentication action](https://github.com/rust-lang/crates-io-auth-action) exchanges it for a temporary publishing token. Keep personal Cargo tokens out of GitHub secrets.

Restrict who can push release tags and edit workflows. In GitHub, you can also restrict the `crates-io` environment to release tags. See [Trusted Publishing](https://crates.io/docs/trusted-publishing/) for setup details.

## Prepare a release

Choose an unused version. The example below uses `0.1.1`. From the repository root, run the following commands with Python 3 and a current stable Rust toolchain. If the local Cargo cache is empty, run `cargo fetch --locked` first.

```sh
python3 scripts/version.py --bump 0.1.1
python3 scripts/version.py --tag v0.1.1
git diff -- Cargo.toml Cargo.lock
```

Review the workspace version, the three dependency pins, and the four lockfile entries. Commit both files and merge the release changes into `main`. Wait for CI to pass.

## Publish the reviewed commit

Pushing the tag publishes source code and the bundled web UI publicly. From a clean checkout of the reviewed commit, run these commands.

```sh
git tag v0.1.1
git push origin v0.1.1
```

Open **Actions → Publish Brago**. The workflow checks the tag, runs tests, and builds the platform binaries. It then builds the web UI for the server crate and runs Cargo's workspace publisher in dependency order. A separate job installs the exact version from crates.io and runs the smoke tests.

If a job fails, check which versions reached crates.io before retrying. A published version cannot be overwritten. If only verification failed, rerun that job. If you need to change published code, prepare a new version and tag.
