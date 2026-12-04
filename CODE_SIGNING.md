# Code signing

## Current status

**The Windows program is not signed.** An application to [SignPath Foundation](https://signpath.org) (free code signing for open-source projects) was rejected, and
no further application is planned. No signing key or certificate exists anywhere, the releases stay unsigned, and the README and the release notes say so.
Windows SmartScreen or a security product may warn about an unknown program; see the README for what to do. Check a download against its `.sha256` file before you unzip it.

## How a release is built

- **Repository (the official source):** <https://github.com/nathak/karsenia>. Releases: <https://github.com/nathak/karsenia/releases>.
- Release programs are built by GitHub Actions on GitHub-hosted runners from the tag of the release
  ([`.github/workflows/release.yml`](.github/workflows/release.yml)); the tag must equal the version in `Cargo.toml`, the Rust toolchain is pinned, the build uses
  `--locked`, and the Linux test suite runs first. Since version 0.1.3 no release program is built on anyone's own computer.
- The macOS app carries only an ad-hoc signature (no Apple developer signature, no notarization).

## Privacy

Karsenia contains no analytics, crash reporting or update check and has no HTTP or TLS client of its own; it makes no network request to any fixed address. What
goes over the network is done by programs it starts: the `claude` program (to Anthropic, or to a gateway the user configured) and, when the user installs a plug-in, the
download that `claude` makes. Chats, notes and settings are kept in the user's own data folder. The full statement is the privacy policy:
<https://j2w2-karsenia.web.app/privacy/> (the same site will be served at karsenia.j2w2.org). Details of what the app stores and starts are in
[docs/NOTES.md](docs/NOTES.md#security).

## Software behaviour

The program does not change the user's system outside its own data folder, the projects the user opens and the git worktrees the user asks for; it is a portable
program with nothing to install, and [the README](README.md#download) says how to remove it.
