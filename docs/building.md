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

`BIFOLD_LANGUAGE=pt scripts/test-ui.sh` runs the same checks in another language.

No test touches files outside temporary folders. `BIFOLD_TEST_TRASH=1 scripts/test-ui.sh` checks the real Trash and takes its file out again.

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

## Linux

You need [Rust](https://rustup.rs), the GTK 4.12 development files and, for the package, `dpkg-deb`. On Debian and Ubuntu:

```sh
sudo apt install build-essential pkg-config libgtk-4-dev libarchive-tools
scripts/package-linux.sh                       # .deb and .tar.gz in dist/
bifold --self-test pictures                    # drives the real windows, in a temporary folder
```

The self-test leaves small files in the Trash. With `BIFOLD_RCLONE=/path/to/rclone` it also connects to a server that runs only for the test. Without a screen, put `dbus-run-session -- xvfb-run -a` in front. The server part needs an unlocked password store.

`scripts/test-linux-keys.sh` drives the finished program with a real keyboard, on a screen of its own (needs `xvfb`, `openbox` and `xdotool`).

For the other processor, for example Intel/AMD on ARM:

```sh
sudo dpkg --add-architecture amd64 && sudo apt update
sudo apt install gcc-x86-64-linux-gnu libgtk-4-dev:amd64
rustup target add x86_64-unknown-linux-gnu
scripts/package-linux.sh amd64
```

## Dependencies

After changing them, run `python3 scripts/notices.py`. It refreshes the notices and `sbom.cdx.json` and stops at unknown licences.
