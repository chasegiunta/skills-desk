<p align="center">
  <img src="docs/icon.webp" width="128" height="128" alt="Skills app icon: a black keycap with a white slash">
</p>

<h1 align="center">Skills</h1>

<p align="center">
  A Mac app for managing agent skills from <a href="https://skills.sh">skills.sh</a>,
  built with <a href="https://github.com/longbridge/gpui-kit">GPUI Kit</a>.
</p>

![Installed skills grouped by repo: the repo list, its skills, and the selected skill's details and instructions](docs/browse.webp)

The app is a front end for `npx skills`, not a second implementation of it.
Every list, install, removal, update and search runs the same CLI you run in a
terminal, so the app and `npx skills` always show the same thing:

| In the app | Command it runs |
| --- | --- |
| Open Global / a project | `npx skills ls --json [-g]`, then `npx skills check [-g]` |
| Add Skill | `npx skills add <package> -y [-g] [--agent …]` |
| Remove | `npx skills remove <name> -y [-g]` |
| Update / Update N | `npx skills update [names…] -y -g\|-p` |
| Install N New (repo view) | `npx skills update --discover --source <repo> -y -g\|-p` |
| Search skills.sh | `npx skills find <query>` |
| Select a search result | `npx skills use <owner/repo@skill>` (reads SKILL.md; installs nothing) |

Two lookups have no CLI command, so the app calls the documented API of the
same `skills` package that `npx skills` runs (`npx -p skills`):
`getSupportedAgents()` / `detectAgents()` for the Add Skill agent picker, and
`resolveSource(repo)` to list a repo's skills with descriptions.

Installed skills are grouped by the repo they came from. The app reads
`skills check` instead of showing its log: skills with an update get an
Update badge, and each repo heading shows how many skills it has added since
you installed from it. Select a heading to see those new skills, install
one, or install them all.

Add Skill installs to the agents `npx skills add -y` would pick, unless you
choose agents yourself; then it passes them as `--agent`.

![The Add Skill dialog: package, destination, and the agents to install to](docs/add-skill.webp)

Global commands run from your home folder; project commands run in the
project folder. Lists reload when the window regains focus, so changes made in
a terminal appear on their own. The status bar shows the last command, and
**Activity** shows every command with its full output.

The app reads each skill's `SKILL.md` to show its description and
instructions. Search results open in the app too: `skills use` prints the
skill's `SKILL.md` without installing it or counting an install, and any
skills.sh audit warning it prints is shown with it.

![Searching skills.sh, with the selected skill's SKILL.md read in the app](docs/search.webp)

The app stores only its own preferences, in
`~/Library/Application Support/Skills Desk/config.json`: the project folders
in the sidebar and the appearance (Light, Dark, or Auto to follow the
system), set in the sidebar footer.

## Requirements

- Node.js with `npx` on your login shell's `PATH` (nvm, fnm, volta and
  Homebrew all work). To use a specific `npx`, set `SKILLS_DESK_NPX`.
- Rust 1.100 or later to build (GPUI Kit 0.13 needs it).

## Install

```bash
brew tap chasegiunta/tap
brew trust chasegiunta/tap
brew install --cask skills
```

Or download the DMG from [Releases](https://github.com/chasegiunta/skills-desk/releases).
The app updates itself with [Sparkle](https://sparkle-project.org)
(**Skills → Check for Updates…**).

## Build and run

```bash
cargo run
```

Build `Skills.app` (written to `target/release/bundle/Skills.app`, ad-hoc
signed):

```bash
./script/bundle-macos.sh
```

## Releasing

Bump `version` in `Cargo.toml`, commit, then tag and push:

```bash
git tag v0.2.0 && git push origin v0.2.0
```

`.github/workflows/release.yml` then builds a universal app, signs it with
the Developer ID certificate, notarizes and staples the DMG, signs the
Sparkle feed (`appcast.xml`), publishes both on GitHub Releases, and points
the cask in [chasegiunta/homebrew-tap](https://github.com/chasegiunta/homebrew-tap)
at the new DMG. The installed app finds the update through
`releases/latest/download/appcast.xml`.

The workflow needs these repository secrets:

| Secret | What it is |
| --- | --- |
| `MACOS_CERT_P12` | Developer ID Application certificate and key, exported as .p12, base64 |
| `MACOS_CERT_PASSWORD` | The .p12's password |
| `NOTARY_APPLE_ID` | Apple ID used to notarize… |
| `NOTARY_PASSWORD` | …and an [app-specific password](https://account.apple.com) for it |
| `NOTARY_KEY_P8`, `NOTARY_KEY_ID`, `NOTARY_ISSUER_ID` | Or, instead of the two above: an App Store Connect API key (.p8 contents, key ID, issuer ID) |
| `SPARKLE_PRIVATE_KEY` | The Sparkle update key: `generate_keys --account chasegiunta.skills -x <file>` |
| `TAP_TOKEN` | A token that can push to chasegiunta/homebrew-tap |

`script/release.sh` runs the same steps on a Mac (see its header for the
environment variables); `SKIP_NOTARIZE=1` makes a local dry run. To release
or sign feeds from another Mac, import the update key there with
`vendor/Sparkle/bin/generate_keys --account chasegiunta.skills -f <file>`.

## App icon

`icon/Skills.icon` is an Icon Composer document: layered SVGs that macOS
renders as a Liquid Glass icon: a black keycap filling the tile with a white
slash, the same in light and dark (macOS derives its tinted and clear looks;
`icon/preview.png`). The bundle script compiles it with Xcode's
`actool` into `Assets.car`, plus `Skills.icns` for macOS before 26.

- Tweak it visually: open `icon/Skills.icon` in Icon Composer (inside Xcode).
- Or edit the generators and re-run them: `icon/make_layers.py` draws the
  keycap and slash, `icon/make_icon_json.py` sets colors, glass and shadows.
- Preview every look with Apple's renderer: `icon/render.sh <dir>`, then
  `icon/sheet.sh <dir> out.png` for a side-by-side sheet.

## Tests

```bash
cargo test
```

`tests/ui.rs` is a GPUI Kit UI integration test: it opens the real window
headlessly against `tests/fixtures/fake-npx`, then lists and checks, opens a
repo, updates, installs its new skills, removes (after the confirmation),
adds with default and chosen agents, searches and reads a result, and switches appearance, checking each issued
`skills` command and what the window shows afterwards.

`tests/real_cli.rs` calls the real package read-only (needs network):

```bash
cargo test --test real_cli -- --ignored
```

## Windows and Linux

The code has no macOS-only dependencies. On Linux it reads `PATH` from your
login shell as on macOS; on Windows it looks up `npx.cmd` on the app's own
`PATH`. Not built or tested on either yet, and there is no packaging script
for them.

## License

[MIT](LICENSE)
