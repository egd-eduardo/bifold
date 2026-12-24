# Building and testing

```sh
scripts/build-all.sh            # everything this computer can build, into dist/
scripts/build-all.sh --test     # the same, after the tests
```

It ends with a list of what was built, what was skipped and why.

## macOS

You need Apple's Command Line Tools (`xcode-select --install`) and a current stable [Rust](https://rustup.rs). Xcode is not needed.

```sh
scripts/package-macos.sh        # dist/Bifold.app and a .dmg
```

While developing:

```sh
cargo build --release -p bifold-ffi && cd macos && swift run Bifold
```

After changing the engine, build it before the app: Swift links the finished library.

## Tests

```sh
cargo test --workspace          # engine, in temporary folders
cargo clippy --workspace --all-targets
scripts/test-volumes.sh         # moves between APFS and exFAT disk images
scripts/test-ui.sh [folder]     # drives the real windows; saves pictures if given a folder
cargo run --release --example bench -p bifold-core
```

No test touches files outside temporary folders. `BIFOLD_TEST_TRASH=1 scripts/test-ui.sh` checks the Trash and leaves one small file there.

`BIFOLD_SETTINGS=/path/to/file.json` makes the app use other settings. Yours are in `~/Library/Application Support/Bifold/settings.json`.

## Windows

You need [Rust](https://rustup.rs) with the Microsoft build tools, and [Inno Setup 6](https://jrsoftware.org) for the installer.

```powershell
scripts/package-windows.ps1                    # portable ZIP and installer in dist/
dist\x64\Bifold.exe --self-test pictures       # drives the real windows, in a temporary folder
```

The self-test leaves one small file in the Recycle Bin. On a Mac, the code can be checked without a linker:

```sh
cargo clippy -p bifold --target x86_64-pc-windows-msvc
```

With [llvm-mingw](https://github.com/mstorsjo/llvm-mingw), a Mac can also build the programs and portable ZIPs. Releases are made like this; only the installers are compiled on Windows.

```sh
rustup target add aarch64-pc-windows-gnullvm x86_64-pc-windows-gnullvm
LLVM_MINGW=/path/to/llvm-mingw scripts/package-windows.sh
```

## Dependencies

After changing them, run `python3 scripts/notices.py`. It refreshes the notices and `sbom.cdx.json` and stops at unknown licences.
