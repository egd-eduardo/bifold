# Releasing

1. Update `VERSION` and `CHANGELOG.md`. Versions have four parts: 0.7.0.1 to 0.7.0.9, then 0.7.1.0. Cargo knows three, so `version` in `Cargo.toml` is the same without the last; a test compares them. Read README.md and the roadmap once: do they still describe this version?
2. Bring [the architecture review](architecture-review.md) up to date, as its last section says, and the help behind F1 (`engine/core/help`). Both have to describe this version.
3. Run all tests in [building.md](building.md), `python3 scripts/notices.py` and `python3 scripts/vulnerabilities.py`.
4. `scripts/package-macos.sh`.
5. On Windows, run `scripts/package-windows.ps1` for each processor (`-Target`, `-Name`), which makes the program, the ZIP and the installer; install, and run `Bifold.exe --self-test pictures`.
6. On Linux, run `scripts/package-linux.sh` for `arm64` and `amd64`, install each, and run `bifold --self-test pictures`.
7. Open the app from the disk image and try a copy, an archive and a delete.
8. With all files and their `.sha256` in one folder, run `swift scripts/sign-release.swift sign FOLDER W.X.Y.Z`. macOS asks for consent to use the key. This writes `update.txt`; without it, or if it belongs to other files, installed copies do not find or do not accept the release.
9. Tag `vW.X.Y.Z`, push, and attach all files, their `.sha256`, `update.txt` and the PDF of `scripts/review.py --pdf` to a GitHub release.

`python3 scripts/counts.py` shows the downloads and video views so far and the change since it was last run. It saves each reading in `counts.jsonl`, which is not in git.

## The key for updates

It is in the login keychain of the maintainer’s Mac, as “Bifold release signing key”. `swift scripts/sign-release.swift backup FILE` copies it to a file: keep that offline and private, since whoever has it can sign an update. `restore FILE` puts it on another Mac. The public half is in `engine/core/src/update.rs`.

To try a whole update, make a key with `BIFOLD_SIGNING_KEY=FILE`, build a lower version with `BIFOLD_TEST_UPDATES="file:///folder|PUBLIC-KEY"`, and lay the folder out as `latest/download/update.txt` and `download/vW.X.Y.Z/…`.

## Signing and notarisation

The default build has an ad-hoc signature, so macOS asks people to approve it once. To remove that step, join the Apple Developer Program, create a *Developer ID Application* certificate, store credentials once with `xcrun notarytool store-credentials bifold`, then:

```sh
SIGN_ID="Developer ID Application: NAME (TEAM)" scripts/package-macos.sh
xcrun notarytool submit dist/Bifold-*.dmg --keychain-profile bifold --wait
xcrun stapler staple dist/Bifold-*.dmg
```

`notarytool` comes with Xcode. The scripts have been run only without a certificate.
