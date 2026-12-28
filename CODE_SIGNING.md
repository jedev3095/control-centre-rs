# Code signing policy

**Releases are not signed yet.** This page says how they will be, once the project has been accepted by SignPath Foundation. Until then, only download Control Centre from this repository's [releases page](../../releases).

Free code signing provided by [SignPath.io](https://signpath.io), certificate by [SignPath Foundation](https://signpath.org).

## Roles
- Committers and reviewers: [jedev3095](https://github.com/jedev3095)
- Approvers: [jedev3095](https://github.com/jedev3095)

Changes proposed by anyone else are reviewed by a committer before they are merged.

## How releases are made
- Every release is built by [GitHub Actions](.github/workflows/build.yml) from the source at its version tag, never on someone's own computer.
- Only `ControlCentre.exe`, built from this repository, is submitted for signing.
- An approver approves each signing request by hand.

## Privacy
This program will not transfer any information to other networked systems unless specifically requested by the user or the person installing or operating it.

It has no accounts, analytics or update checks. Buttons that open a website or another app hand over to that program, which has its own privacy policy. Settings stay in `%APPDATA%\ControlCentre`.

## Changes to your system
Control Centre changes Windows settings only when you use the matching control, such as dark mode, night light, HDR or power mode. **Start with Windows** is off until you turn it on. [How to remove it](README.md#download).

## Reporting a problem
Open an [issue](../../issues). If you think a signed file breaks SignPath Foundation's rules, you can also write to support@signpath.io.
