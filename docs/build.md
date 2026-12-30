# Build and verify on Windows

Use Windows 11 x64, an installed Microsoft Edge WebView2 Runtime and a recent stable Rust toolchain with the 2024 edition, Clippy and rustfmt. The verified build used Rust 1.100.1, the Windows GNU target and MinGW-w64. Install a matching linker and `dlltool` for that target. The optional JavaScript fixture check uses Node.js, without npm packages. No Python, CUDA toolkit, model download or cloud account is required for the classifier workflow.

### Build

From the repository root, run the following in PowerShell.

```powershell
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
cargo build --locked --release --features preview
$env:HREN_PREVIEW = Join-Path ([IO.Path]::GetTempPath()) ([guid]::NewGuid().ToString())
$env:HREN_VIEW = '1366x768x150'
Start-Process -FilePath (Join-Path $release 'hren-studio.exe') -Wait -WindowStyle Hidden
Get-Content (Join-Path $env:HREN_PREVIEW 'report.json')
Remove-Item Env:HREN_PREVIEW, Env:HREN_VIEW
cargo build --release --locked
```

The dimensions describe the content surface in pixels. The third number is the WebView zoom percentage. This checks responsive layout. Native title bars and OS file dialogs are outside the surface. Keep generated profiles and local data out of source control.

### Optional checks

```sh
cargo run --locked --release --example measure
node tests/templates.cjs
node tests/distribution.cjs
```

The first command trains the demo, checks six illustrative messages and measures 500 executions. The second compares the editor templates against the fixtures consumed by the Rust integration suite. The last checks the package version, licensing metadata and notice index for the locked Windows dependencies. It does not establish redistribution rights. See [verification](verification.md) for scope and measured results.
