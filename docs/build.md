# Build and verify on Windows

Use Windows 11 x64, an installed Microsoft Edge WebView2 Runtime and a recent stable Rust toolchain with the 2024 edition, Clippy and rustfmt. The verified build used Rust 1.100.1, the Windows GNU target and MinGW-w64. Use the GNU host toolchain with `rust-lld` and `dlltool`. Install x64 MinGW-w64 binutils and add its `bin` directory to `PATH`. Check that `as.exe --version` reports a target such as `x86_64-w64-mingw32`. The Rust copy of `dlltool` calls this assembler to create import libraries. A missing assembler can cause a `dlltool: CreateProcess` build error. The UI tests and release script use Node.js 24 without npm packages. No Python, CUDA toolkit, model download or cloud account is required for the classifier workflow.

### Verified build

Start PowerShell 7 at the repository root. Use an x64 Windows host toolchain. The check script sets up the GNU tool paths and stages the verified x64 loader automatically.

```powershell
./scripts/check-windows.ps1 -ExpectedAbi gnu -Smoke -Preview
```

This runs formatting checks, Clippy, debug and release tests, a release build and Windows resource checks. The optional `-Smoke` flag starts Studio with a temporary profile and checks that the renderer responds. The optional `-Preview` flag checks 33 application frames at 1366×768 with 150% WebView zoom. It builds an instrumented executable separately and verifies that the standard release executable is restored. On an MSVC host, use `-ExpectedAbi msvc` with the C++ build tools and Windows SDK installed. The release executable is in the Cargo target directory under `release/hren-studio.exe`.

### Manual build

From the repository root, run the following in PowerShell. On a GNU host use Rust’s bundled linker to read the embedded Windows resources. Keep these environment variables set in the same terminal for preview and benchmark builds.

```powershell
if ((rustc -vV) -match 'host: x86_64-pc-windows-gnu') {
    $tools = Join-Path (rustc --print sysroot) 'lib/rustlib/x86_64-pc-windows-gnu/bin'
    $env:PATH = "$tools;$tools/self-contained;$env:PATH"
    $env:CARGO_TARGET_X86_64_PC_WINDOWS_GNU_LINKER = 'rust-lld'
}
cargo build --locked --release
```

Cargo needs access to its registry on the first build. Use `--offline` when the required crates are already cached. If the GNU linker fails on a non-ASCII path, set `CARGO_TARGET_DIR` to an ASCII-only local build folder and rebuild. The following commands assume the host toolchain is the chosen build target.

```powershell
$target = if ($env:CARGO_TARGET_DIR) { $env:CARGO_TARGET_DIR } else { 'target' }
$release = Join-Path $target 'release'
if ((rustc -vV) -match 'host: x86_64-pc-windows-gnu') {
    $metadata = cargo metadata --format-version 1 --locked --filter-platform x86_64-pc-windows-gnu | ConvertFrom-Json
    $binding = $metadata.packages | Where-Object name -eq 'webview2-com-sys'
    $loader = Join-Path (Split-Path $binding.manifest_path) 'x64/WebView2Loader.dll'
    Copy-Item -LiteralPath $loader -Destination $release
}
& (Join-Path $release 'hren-studio.exe')
```

The Windows GNU build loads the x64 WebView2 loader next to the executable. The MSVC binding links its loader statically. The MSVC path is configured for CI and has not been verified locally. See [dependency and distribution notes](licenses.md) before sharing binaries. Keep the loader and application together when moving a local GNU build.

### Check the installation

Run **Try Demo → Test graph → Run test**. For the default English message the expected label is `Delivery`. Save, reopen and run it again. The packaged application also accepts `--smoke` to start the real renderer with a temporary profile and exit when initialization finishes.

The development feature `preview` runs in-process UI checks. Use an empty disposable directory. This mode writes sample project and model files, a private WebView2 profile, PNG frames and a JSON report. Only the application's own content is captured. The following example assumes the GNU loader setup above.

```powershell
if ((rustc -vV) -match 'host: x86_64-pc-windows-gnu') {
    $tools = Join-Path (rustc --print sysroot) 'lib/rustlib/x86_64-pc-windows-gnu/bin'
    $env:PATH = "$tools;$tools/self-contained;$env:PATH"
    $env:CARGO_TARGET_X86_64_PC_WINDOWS_GNU_LINKER = 'rust-lld'
}
cargo build --locked --release --features preview
$env:HREN_PREVIEW = Join-Path ([IO.Path]::GetTempPath()) ([guid]::NewGuid().ToString())
$env:HREN_VIEW = '1366x768x150'
Start-Process -FilePath (Join-Path $release 'hren-studio.exe') -Wait -WindowStyle Hidden
Get-Content (Join-Path $env:HREN_PREVIEW 'report.json')
Remove-Item Env:HREN_PREVIEW, Env:HREN_VIEW
cargo build --release --locked
```

The dimensions describe the content surface in pixels. The third number is the WebView zoom percentage. This checks responsive layout. Native title bars and OS file dialogs are outside the surface. Keep generated profiles and local data out of source control.

### UI checks and benchmark

```sh
node tests/check-ui.cjs
cargo run --locked --release --example measure
```

The Node command checks syntax, desktop routes, the five graph templates, the view model and the dependency and license inventory. The benchmark trains the original classifier demo, checks six illustrative messages and measures 500 executions. Integration tests train the new heterogeneous expert networks, check recurrence and evaluate separate datasets. It also compares the gate and mean on 24 separate examples and runs the local reply generator twice. See [verification](verification.md) for the scope of the checks.

### Build the release packages

Use a clean Git checkout on the Windows GNU host. Install Git, PowerShell 7, Node.js 24 and the Rust components listed above. The MSI build also uses the x64 .NET Framework 4.8 C# compiler, Windows Installer automation, MakeCab and Expand. The C# helper handles the installation identity. Neither the portable distribution nor the training engine uses it. Choose a new directory for both ZIPs, the MSI and the checksums.

```powershell
./scripts/package-windows.ps1 -OutputDirectory ./dist/0.2.0 -Smoke -Preview
./scripts/verify-release.ps1 -Directory ./dist/0.2.0
Get-ChildItem ./dist/0.2.0 -Include *.zip,*.msi -File -Recurse | Get-FileHash -Algorithm SHA256
```

The script runs the checks, exports the committed source tree and copies an explicit list of runtime files, instructions and notices into the Windows archive. It refuses to overwrite a previous output directory. Compare the digests with `SHA256SUMS.txt`. Inspect the archive contents, try the extracted program, and build the extracted sources separately. ZIP timestamps may differ between runs.

The verification script checks both ZIPs against the current commit. It also checks MSI tables, the action sequence, the embedded helper and the ten payload files. During packaging the helper is compared with the freshly compiled binary. For a separate verification, supply `-IdentityExecutable` with that exact file to check it against an independent copy. Use `-Revision` to select a different local commit. It checks paths and sizes, hashes the source files and notices against their Git objects, verifies the loader digest and inspects the version, architecture and path strings of the executable. Verify the origin of the checksum file before relying on it. A checksum distributed with a binary cannot prove who built it.

### Test the installation

Use a clean Windows profile and a package you built and verified yourself. This test installs the current-user application, checks key policy and certificate possession, starts the installed renderer, repairs it and checks for cleanup after removal. It refuses to overwrite an existing installation or log directory. Keep verbose logs private.

```powershell
$msi = './dist/0.2.0/HREN-Studio-0.2.0-win64.msi'
$digest = (Get-FileHash -LiteralPath $msi -Algorithm SHA256).Hash
$logs = Join-Path ([IO.Path]::GetTempPath()) ([guid]::NewGuid().ToString())
./scripts/test-msi.ps1 -Path $msi -ExpectedSha256 $digest -LogDirectory $logs
```

To exercise a major upgrade, supply `-PreviousPath` and `-PreviousSha256` for a trusted, locally verified older Studio MSI. The optional test installs that package first and checks that the new version replaces its Windows Installer registration while retaining its valid local identity.

See [installation and recovery](installation.md) and [hardware training checks](verification.md#cpu-and-gpu-training).

### Optional signing

By default the app, identity helper and MSI are unsigned. The per-user installation certificate cannot serve as a publisher certificate. To sign all three files, pass `-SigningThumbprint` with the 40 hexadecimal digits of an installed code-signing certificate. The script requires a unique, valid certificate with a private key and a chain that can be verified offline in Windows. Pass the same thumbprint to `verify-release.ps1` to require the signature. Keep private keys outside the repository. No timestamp service is configured by default. Only supply `-TimestampServer` with an explicit HTTPS address when use of that external service is authorized. The signing path has not been tested with a trusted certificate on the reference machine.

### Continuous integration

The [workflow](../.github/workflows/ci.yml) runs on pushes, pull requests and manual dispatch. Linux checks the portable Rust targets, renderer modules and release metadata. Windows checks both host toolchains and exercises packaging on GNU. The GNU job also runs the in-process WebView2 checks in a hidden window and verifies both archives and the MSI. It tests installation, repair and removal on the runner. Hardware GPU tests run separately on a physical adapter. The workflow has read-only repository access and does not publish artifacts.
