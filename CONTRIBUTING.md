# Contributing to HREN Studio

Start with the [build guide](docs/build.md) and run **Try Demo**. For a bug report, reduce the problem to a short example using synthetic data. Include Studio and Windows versions, the template, the input text and the expected class. Report sensitive problems privately using [SECURITY.md](SECURITY.md).

Keep a pull request focused on one user-visible change. Explain the behavior before and after the patch and include the steps used to test it. Use English for code comments and supply English and Russian strings together. Preserve loading of existing project files or document a versioned migration and add a fixture. Keep experimental features outside the initial workflow until they have an execution path and tests.

Run the following checks from the repository root.

```sh
cargo fmt --all --check
cargo clippy --locked --all-targets --all-features -- -D warnings
cargo test --locked
node tests/check-ui.cjs
cargo build --locked --release
```

On Windows you can run `./scripts/check-windows.ps1 -Smoke` in PowerShell 7 for the Rust and desktop checks. Run `node tests/check-ui.cjs` with Node.js 24 for the presentation and release checks. No npm installation is required. The [CI workflow](.github/workflows/ci.yml) also exercises both Windows toolchains.

Keep computation and file validation in Rust, command state in the view model and window events in the UI binding layer. See [architecture](docs/architecture.md) for the file map. If you change templates, regenerate the shared fixtures using `node tests/templates.cjs --write`, inspect the diff and verify their predictions in Rust. For UI changes, check both themes at a narrow window width as well as a large display. See [adding a module](docs/modules.md) for the model contract.

Include only material you are entitled to contribute. Do not commit project files, training corpora, weights, credentials, private paths or build output. Identify the origin and license of any code, data or assets from other sources.

## Rights in contributions

The public project is licensed under [GPL-3.0-only](LICENSE). Submit changes for that edition under the same license. Contributors retain their copyright. A pull request does not, by itself, give the maintainer a separate right to license your contribution under proprietary terms.

If a change is also intended for the separately licensed edition, the maintainer will arrange any additional permission with the relevant rights holders before including it there. See [commercial licensing](COMMERCIAL.md).
