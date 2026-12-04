# Code signing: where the repository stands

Status: **the program is not signed, and no signing is planned.** The application to [SignPath Foundation](https://signpath.org) was rejected, and the owner
will not apply again for now (decision of 2026-12-04). The Windows `.exe` is unsigned, no signing key or certificate exists anywhere (repository, CI, secrets),
and the README, the wiki and the release text say so. `packaging/sign-windows.ps1` remains for a person or a company that signs on their own PC with a
certificate they trust; it does not make a security product trust the program. The policy page is [`CODE_SIGNING.md`](../CODE_SIGNING.md).

What came out of the preparation and stays true:

- **License.** The source code is MIT; the desktop app links Slint under its Royalty-free Desktop License; version 0.1.5 alone was released as GPL-3.0-only
  (Slint under its GPLv3 option). `LICENSE`, `THIRD-PARTY-NOTICES.txt` (made by `packaging/make-third-party-notices.py`; regenerate it when the dependencies
  change), `SECURITY.md` and `CONTRIBUTING.md` describe it.
- **Builds.** `release.yml` builds on clean GitHub-hosted `ubuntu-24.04` runners from the tag; the tag must equal the `Cargo.toml` version, Rust is pinned, the
  build uses `--locked`, and the Linux test suite runs first. The `.sha256` of each zip is the way to check a download.
- **Version information.** The `.exe` carries a version-info resource (product name, version, copyright; `build.rs`). The zip's read-me files say how to remove the
  program (portable, nothing installed).
- **Privacy audit** (code of v0.1.1 and v0.1.4): the app has no HTTP/TLS client, no analytics, crash reporting or update check; its sockets are local;
  everything that goes out is done by `claude` (or a gateway or web task the user configured) and by plug-in installs through `claude`. The app starts `claude` by
  itself at start-up (named chats, no message) and when Settings or the usage panel is opened. Later versions were not audited again as a whole.
