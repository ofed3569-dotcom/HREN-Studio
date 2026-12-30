# License inventory

This inventory covers the dependency versions recorded in `Cargo.lock` for HREN Studio 0.1.0. It records declared terms and the evidence available locally on 30 December 2026. A package declaration alone does not establish that all rights for distributing the application or its binary have been cleared.

## Rust dependencies

The [dependency inventory](dependencies.csv) includes a row for each of the 265 registry package/version pairs in the lockfile. The application license is described below. Dependency membership was checked using both `cargo metadata` and `cargo tree` with `--locked --offline` for the `x86_64-pc-windows-gnu` target, with default features and with `preview` enabled.

| Scope | Package/version pairs |
|---|---:|
| Windows runtime dependency closure | 70 |
| Windows build dependency closure, including procedural macros | 20 |
| Included in both closures | 3 |
| Distinct Windows dependencies | 87 |
| Other lockfile dependencies | 178 |

The optional `preview` feature changes which application code is compiled. On this target and lockfile, both the resolved package set and dependency feature sets are identical to the default configuration. Wry already depends on `webview2-com`. The inventory therefore records the runtime and build classifications for both configurations.

The CSV columns `windows_runtime`, `windows_build`, `preview_runtime` and `preview_build` contain `1` for membership and `0` for absence. A build dependency includes dependencies reached through a build-script or procedural-macro edge, including their transitive dependencies. Runtime membership indicates a normal dependency path for native target code. These are Cargo resolution classifications. They do not measure precisely which bytes, generated code or data are present in the linked executable. `other lockfile dependency` means a package is outside the Windows closure examined here, for example a dependency restricted to another operating system.

The `declared_license` column preserves the exact manifest license field. The `license_expression` column gives its SPDX expression, including normalization of the legacy slash-separated alternatives `MIT/Apache-2.0` and `Unlicense/MIT`. `NOASSERTION` identifies licenses for which exact-version terms were unavailable locally. Each row also includes the Cargo.lock SHA-256 checksum, the evidence type and the presence of locally collected named license or notice files.

The exact-version manifests were read from 113 crate archives, including all 87 Windows dependencies. Their SHA-256 values matched the checksums in Cargo.lock. For 152 other lockfile packages, the local sparse registry contained a record matching name, version and checksum but omitted the license field. Those rows remain `NOASSERTION`. No license has been inferred from a different version or from a package name. Completing the license inventory for other targets requires obtaining the corresponding manifests and notices.

### Windows dependency declarations

| License expression | Distinct package/version pairs |
|---|---:|
| `MIT OR Apache-2.0` | 52 |
| `Apache-2.0 OR MIT` | 4 |
| `MIT` | 7 |
| `Apache-2.0` | 1 |
| `Apache-2.0 AND MIT` | 1 |
| `Unicode-3.0` | 18 |
| `(MIT OR Apache-2.0) AND Unicode-3.0` | 1 |
| `Unlicense OR MIT` | 1 |
| `MIT OR Apache-2.0 OR Zlib` | 1 |
| `CC0-1.0 OR MIT-0 OR Apache-2.0` | 1 |

The combined expressions matter. `dpi` declares both Apache-2.0 and MIT and contains a separate `LICENSE-LIBM-MIT`. `unicode-ident` requires Unicode-3.0 in addition to the selected MIT or Apache-2.0 alternative. The ICU and related Unicode crates carry their own Unicode license texts and data notices. Tao and Wry include SPDX notice files, and Crossbeam includes a third-party license file. Preserve these upstream notices, copyright statements and applicable license terms when preparing a distributable product.

The [notice index](../THIRD-PARTY-NOTICES.txt) maps each Windows package to its texts or upstream license URL. The 154 available named files from 84 packages were checked against the exact crate archives. Identical texts appear once. The result also includes notices for target-specific sources. Open Settings → About HREN Studio to read the bundled texts offline. The three missing standalone license texts are for `webview2-com` 0.39.1, `webview2-com-macros` 0.8.1 and `webview2-com-sys` 0.39.1. Their Cargo manifests declare MIT. The notice index links to the applicable source revisions. Obtain and verify those upstream statements before distributing binaries. The CSV records each gap.

## Windows and Microsoft WebView2

The Windows app uses the WebView2 runtime and associated native loader. The `webview2-com-sys` 0.39.1 crate's local build script copies Microsoft `WebView2Loader.dll`, its import library, and `WebView2LoaderStatic.lib` for supported architectures into Cargo's build output. In `src/lib.rs`, it selects a dynamic loader link for non-MSVC targets, including the audited Windows GNU target, and a static loader link for MSVC targets. MIT metadata for the Rust bindings does not establish the terms of Microsoft's binaries or SDK.

The Microsoft loader DLL and its static and import libraries are outside the Rust-license assessment. Their separate redistribution terms were unavailable in the examined local crate. The source repository excludes those Microsoft binary files. The application requires an appropriately installed WebView2 runtime and compatible loader when used on Windows. The owner must determine the authorized deployment method and applicable Microsoft terms before shipping a loader or a binary containing the static loader. The MSVC build path has not been included in the audited GNU target.

System libraries, the Rust compiler and linker, and other external tools require separate consideration if any of their files are included in a release. The optional native inference worker and its model files, adapters, NVIDIA driver, CUDA, cuBLAS and related libraries are separately installed components. Their rights and redistribution terms are outside this lockfile inventory. See [local worker configuration](local-worker.md).

## HREN Studio

The [copyright notice](../COPYRIGHT) identifies the copyright holder and the license for the original code, interface, documentation, demo data and media in this distribution. [GPLv3](../LICENSE) + [Commercial License](../COMMERCIAL.md) are the two licensing options. Cargo and the source headers use `GPL-3.0-only OR LicenseRef-HREN-Commercial`. The citation file identifies the standard public license. Other terms are available by separate agreement only for material that the copyright holder can license on those terms. See [commercial licensing](../COMMERCIAL.md) and [contribution policy](../CONTRIBUTING.md).

For a binary release, supply the matching, machine-readable corresponding source, build instructions, copyright and license texts. Include the appropriate source for covered dependencies and the [third-party notices](../THIRD-PARTY-NOTICES.txt). Keep separately installed runtimes and proprietary model files under their own terms.
