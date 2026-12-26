# Decisions

Choices made while building, newest last. A choice marked **open** waits for
the maintainer.

## Open

| Date | Subject | Question | Recommendation |
|---|---|---|---|
| 2026-12-26 | Name (T00.1) | Is "Warsha" the final name? See the check below | Keep it as the working name and decide before 0.1 |

### Name check, 2026-12-26

| Place | Result |
|---|---|
| crates.io | `warsha` is free |
| GitHub | The user name `warsha` is taken; this repository is not affected |
| winget | No package found |
| Domains | `warsha.com`, `.dev` and `.app` are registered; no record found for `.io` and `.sh`; `.org` not checked |
| Other products | An App Store app for home maintenance is called "ورشة Warsha" |
| Trademarks | Not checked in any official register. A person must do this |

## Made

| Date | Subject | Decision | Reason |
|---|---|---|---|
| 2026-12-26 | Rust | 1.101.0, pinned in `rust-toolchain.toml` | Current stable; the same compiler everywhere |
| 2026-12-26 | GPUI | `gpui-kit` 1.1.0 with its `gpui-pre`, `component` and `assets` features. It brings `gpui` 0.3.0 | The versions named in SPEC 6.1, with only one copy of GPUI |
| 2026-12-26 | GPUI on Linux | Not built. It is a Windows-only dependency of `warsha-app` | The other crates stay quick to build and test on Linux |
| 2026-12-26 | Licences | Permissive licences and MPL-2.0 are accepted; GPL, LGPL and AGPL are not. `self_cell` offers Apache-2.0 or GPL-2.0, and is used under Apache-2.0 | `deny.toml` checks this on every pull request |
| 2026-12-26 | Limit P1 | 20 MB means 20,000,000 bytes | The stricter reading |
| 2026-12-26 | Task boxes | Boxes are ticked in the first commit of the next branch | A box may only be ticked after its pull request is merged |
| 2026-12-26 | Rules for agents | `AGENTS.md` links to section 1 of `TASKS.md` instead of copying it | One place to change |
