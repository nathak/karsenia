<!-- DRAFT for the owner to confirm before it is pushed: (1) the roles and names below, (2) that multi-factor authentication is on for GitHub (and for SignPath
     once the account exists), (3) the status sentence in "Current status". Nothing in this file may say that signing is active until it is. -->

# Code signing policy

## Current status

**The Windows program is not signed today.** The owner has applied to [SignPath Foundation](https://signpath.org) for free code signing for open-source projects;
the application is pending. Until it is approved **and** a signing step exists in the release workflow, the releases stay unsigned, no signing key or certificate
exists anywhere, and the README and the release notes say so. (Windows SmartScreen or a security product may warn about an unknown program; see the README.)

If the application is approved, this page will state: "Free code signing provided by [SignPath.io](https://signpath.io), certificate by
[SignPath Foundation](https://signpath.org)." It is not stated now because it is not true yet.

## What is signed, and how

- **Repository (the official source):** <https://github.com/nathak/karsenia>. Releases: <https://github.com/nathak/karsenia/releases>.
- **What would be signed:** only the program built from this repository, `karsenia-desktop.exe` inside `karsenia-desktop-<version>-windows-x86_64.zip`.
  Nothing else (not the macOS app, not third-party libraries) is signed under this project's name.
- **Only the release workflow signs.** Release programs are built by GitHub Actions on GitHub-hosted runners from the tag of the release
  ([`.github/workflows/release.yml`](.github/workflows/release.yml)); the tag must equal the version in `Cargo.toml`, the Rust toolchain is pinned, the build uses
  `--locked`, and the Linux test suite runs first. Since version 0.1.3 no release program is built or signed on anyone's own computer, and none will be. A signing
  step would sit between the build artifact and the publishing step ([docs/signing.md](docs/signing.md) describes where), and the checksum would be made after signing.
- **Every signing request is approved by hand** by the Approver named below, who decides whether a release is to be signed.

## Roles

This is a one-maintainer project, so the roles are held by the same person; they are named separately so that the rule is clear.

- **Authors** (may change the source in version control without another person's review): the maintainer, GitHub account **nathak**.
- **Reviewers** (every change proposed by someone who is not an Author is reviewed before it is merged, see [CONTRIBUTING.md](CONTRIBUTING.md)): the maintainer, GitHub account **nathak**.
- **Approver** (approves each signing request): the maintainer, GitHub account **nathak**.

Everyone who has write access to the repository or access to the signing service must use multi-factor authentication for both (to be confirmed by the owner).

## Privacy

Karsenia contains no analytics, crash reporting or update check and has no HTTP or TLS client of its own; it makes no network request to any fixed address. What
goes over the network is done by programs it starts: the `claude` program (to Anthropic, or to a gateway the user configured) and, when the user installs a plug-in, the
download that `claude` makes. Chats, notes and settings are kept in the user's own data folder. The full statement is the privacy policy:
<https://j2w2-karsenia.web.app/privacy/> (the same site will be served at karsenia.j2w2.org). Details of what the app stores and starts are in
[docs/NOTES.md](docs/NOTES.md#security).

## Software behaviour

The program does not change the user's system outside its own data folder, the projects the user opens and the git worktrees the user asks for; it is a portable
program with nothing to install, and [the README](README.md#download) says how to remove it.
