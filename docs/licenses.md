# License inventory

This inventory covers the dependency versions recorded in `Cargo.lock` for HREN Studio 0.5.0. It records declared terms and the available license evidence for the Windows x64 GNU build.

## Optional visual encoder

The [DeiT Tiny model card](https://huggingface.co/timm/deit_tiny_patch16_224.fb_in1k) lists Apache-2.0 for the checkpoint. The weights and upstream implementation are absent from the source archive, portable ZIP and MSI. Studio accepts only the 22,883,348-byte `model.safetensors` at revision `80e968688553f219e4a86f940ed945a23709c16f` with SHA-256 `21d4764d94f6c3ffdb6da3581115a0a1ee2d505537d96883b540e54766407c9e`. See [the upstream file](https://huggingface.co/timm/deit_tiny_patch16_224.fb_in1k/blob/80e968688553f219e4a86f940ed945a23709c16f/model.safetensors) and [model configuration](https://huggingface.co/timm/deit_tiny_patch16_224.fb_in1k/blob/main/config.json).

## Rust dependencies

The [dependency inventory](dependencies.csv) includes a row for each of the 268 registry package/version pairs in the lockfile. The application license is described below. Dependency membership was checked using `cargo metadata` with `--locked --offline --filter-platform x86_64-pc-windows-gnu`, with default features and with `preview` enabled.

| Scope | Package/version pairs |
|---|---:|
| Windows runtime dependency closure | 92 |
| Windows build dependency closure, including procedural macros | 28 |
| Included in both closures | 5 |
| Distinct Windows dependencies | 115 |
| Other lockfile dependencies | 153 |

The optional `preview` feature changes which application code is compiled. On this target and lockfile, both the resolved package set and dependency feature sets are identical to the default configuration. Wry already depends on `webview2-com`. The inventory therefore records the runtime and build classifications for both configurations.

The CSV columns `windows_runtime`, `windows_build`, `preview_runtime` and `preview_build` contain `1` for membership and `0` for absence. A build dependency includes dependencies reached through a build-script or procedural-macro edge, including their transitive dependencies. Runtime membership indicates a normal dependency path for native target code. These are Cargo resolution classifications. They do not measure precisely which bytes, generated code or data are present in the linked executable. `other lockfile dependency` means a package is outside the Windows closure examined here, for example a dependency restricted to another operating system.

The `declared_license` column preserves the exact manifest license field. The `license_expression` column gives its SPDX expression, including normalization of the legacy slash-separated alternatives `MIT/Apache-2.0` and `Unlicense/MIT`. Every row has a license expression. The `source_archive` field links to the exact crate archive. Each row also includes the Cargo.lock SHA-256 checksum, the evidence type and the presence of locally collected named license or notice files.

For 0.5.0, the manifest license fields and SHA-256 digests of 139 locally available crate archives were checked against the inventory and Cargo.lock, including all 115 Windows dependencies. The remaining 129 package/version pairs are outside the Windows closure and retain the verified evidence from the prior inventory. The MPL-2.0 packages in the inventory are outside this Windows target. Scope should be recomputed for a different platform or feature set.

The 0.3.0 Windows runtime additionally uses base64 0.23.1 for lossless, compact floating-point parameter arrays. This version was already present in the lockfile. Its crate archive has SHA-256 `ac07cdecf99051d9a5238b80f35af32cdeba5b336e55d957b318b50137e18da5`. The two included license texts were verified directly against that archive, and the dependency inventory reflects the changed Windows runtime membership.

Version 0.4.0 uses html5ever 0.40.1 and url 2.5.9 for public web-text and caption ingestion. Both versions were already in the lockfile. Fifteen additional package/version pairs are now active on Windows. The 24 named license and notice files for those packages were verified against the exact crate archives and included in the notice index. Native WinHTTP, Windows Imaging Component and Media Foundation calls use Windows system components through the existing `windows` crate.

Version 0.5.0 uses libm 0.2.16, matrixmultiply 0.3.11 and sha2 0.11.3 for visual feature inference and integrity checks. The lockfile adds libm, matrixmultiply and rawpointer. Twelve additional package/version pairs are active on Windows. All 24 named license files for these packages were verified against the exact crate archives and included in the notice index. It also reproduces source-file copyright notices from libm, matrixmultiply and rawpointer, including the terms for the FreeBSD-derived routines in libm that require notices in binary distributions.

### Windows dependency declarations

| License expression | Distinct package/version pairs |
|---|---:|
| `MIT OR Apache-2.0` | 69 |
| `Apache-2.0 OR MIT` | 7 |
| `MIT` | 15 |
| `Apache-2.0` | 1 |
| `Apache-2.0 AND MIT` | 1 |
| `Unicode-3.0` | 18 |
| `(MIT OR Apache-2.0) AND Unicode-3.0` | 1 |
| `Unlicense OR MIT` | 1 |
| `MIT OR Apache-2.0 OR Zlib` | 1 |
| `CC0-1.0 OR MIT-0 OR Apache-2.0` | 1 |

The combined expressions matter. `dpi` declares both Apache-2.0 and MIT and contains a separate `LICENSE-LIBM-MIT`. `unicode-ident` requires Unicode-3.0 in addition to the selected MIT or Apache-2.0 alternative. The ICU and related Unicode crates carry their own Unicode license texts and data notices. Tao and Wry include SPDX notice files, and Crossbeam includes a third-party license file. Preserve these upstream notices, copyright statements and applicable license terms when preparing a distributable product.

The [notice index](../THIRD-PARTY-NOTICES.txt) covers all 115 Windows packages. It includes 204 named files from 112 crate archives, supplementary source-file notices for three of those packages, and three mappings to the upstream MIT text for the remaining bindings. Identical texts appear once. The revisions recorded in the crates point to [webview2-com and webview2-com-sys](https://github.com/wravery/webview2-rs/blob/edc2caf886175ccaebe86078c9cfe1ae2a187328/LICENSE) and [webview2-com-macros](https://github.com/wravery/webview2-rs/blob/dffa41a8a46d3f5565eefbff2de57d38d399f158/LICENSE). Both files were identical, with SHA-256 `0dcf41516e608bbcb6cdc5229feb7b86fe4a643b85e7df251133c93408fdac73`. Read these texts in Settings → About HREN Studio without a network connection.

## Microsoft WebView2 on Windows

The Windows GNU build needs the x64 loader next to the executable. The distributed DLL is byte-identical to both x64 copies in [Microsoft.Web.WebView2 SDK 1.0.3800.47](https://www.nuget.org/packages/Microsoft.Web.WebView2/1.0.3800.47). Its Authenticode signature was valid and identified Microsoft Corporation at verification time. The SDK manifest selects `LICENSE.txt`. For binary redistribution the SDK requires the copyright, terms and disclaimer to accompany the package, and restricts use of names for endorsement. Both `LICENSE.txt` and `NOTICE.txt` from the SDK are reproduced in the notice index and accompany the Windows package.

| File | SHA-256 |
|---|---|
| SDK .nupkg | `56c9f26bdd07916a2d1949fb58a5c7e434dfa1173577dca879206050c4e718db` |
| x64 WebView2Loader.dll | `86545b66cdb0603bc26b626fb9ad610cb6e71f28d468f5ea66df23b03dda96d5` |

The [WebView2 Runtime](https://learn.microsoft.com/en-us/microsoft-edge/webview2/concepts/distribution) is a separate Windows component. Neither Windows distribution ships Edge, a fixed-version browser runtime or a WebView2 installer. The MSI builds its installation helper from [Identity.cs](../installer/Identity.cs) using .NET Framework 4.8. The runtime and Direct3D libraries are Windows prerequisites and are not redistributed. The MSVC toolchain uses a static loader. The packaged binary targets Windows GNU.

The optional native inference worker, third-party model files, adapters, NVIDIA driver, CUDA and related libraries are separately installed and are outside the distribution. See [local worker configuration](local-worker.md).

## HREN Studio

The [copyright notice](../COPYRIGHT) identifies the copyright holder and the license for the original code, interface, documentation, demo data and media in this distribution. [GPLv3](../LICENSE) + [Commercial License](../COMMERCIAL.md) are the two licensing options. Cargo and the source headers use `GPL-3.0-only OR LicenseRef-HREN-Commercial`. The citation file identifies the standard public license. Other terms are available by separate agreement only for material that the copyright holder can license on those terms. See [commercial licensing](../COMMERCIAL.md) and [contribution policy](../CONTRIBUTING.md).

### Distributing the Windows build

Make `hren-studio-0.5.0-source.zip` available alongside `HREN-Studio-0.5.0-win64.zip` and `HREN-Studio-0.5.0-win64.msi` at no additional charge. Keep the corresponding source accessible while distributing the binary. Each Windows package includes [source directions](../SOURCE.txt), the copyright notice, license and [third-party notices](../THIRD-PARTY-NOTICES.txt). The source archive includes build scripts, instructions and the lockfile. See section 6(d) of the [GPL](../LICENSE).

To fetch the Windows dependency sources from the extracted source tree, run `cargo fetch --locked --target x86_64-pc-windows-gnu`. The [inventory](dependencies.csv) gives direct URLs and SHA-256 digests for individual source archives. Verify continued availability and provide a mirror if necessary. Keep separately installed runtimes and model files under their own terms.
