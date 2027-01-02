# UniView for desktop

UniView as an app for Windows and macOS: a fast file manager with the UniView
viewer inside. It copies, moves, renames and finds files like any file manager, and
shows what is in CAD models, drawings and documents without the programs they
were made with. The app is written in Rust with [Tauri](https://tauri.app); the
viewer is the one of this repository, from its sources.

**For users:** [download](https://manu14357.github.io/uniview/download.html),
[all features](https://manu14357.github.io/uniview/desktop.html) and the
[guide](https://manu14357.github.io/uniview/docs/app-start.html), with
[search](https://manu14357.github.io/uniview/docs/app-find.html),
[shortcuts](https://manu14357.github.io/uniview/docs/app-shortcuts.html),
[how an assembly finds its parts](https://manu14357.github.io/uniview/docs/app-look.html#parts)
and [Nearby](https://manu14357.github.io/uniview/docs/app-nearby.html).

The app changes, moves and deletes files only when you tell it to, and sends nothing about
you or your files anywhere; see [Privacy](https://manu14357.github.io/uniview/docs/privacy.html).
The rest of this page is for those who build it.

## Build it

You need [Rust](https://rustup.rs), Node.js 20 or later, and what
[Tauri needs](https://tauri.app/start/prerequisites/): the C++ build tools of
Visual Studio on Windows, Xcode's command line tools on macOS.

```bash
npm install            # in the root of the repository: the viewer
cd desktop
npm install
npm run dev            # the app, with changes to the page at once
npm run build          # the installer (Windows) or the app and disk image (macOS)
```

The app for both kinds of Macs in one:
`npm run build -- --target universal-apple-darwin`.

On Windows it also builds with the GNU toolchain, without Visual Studio: set
`RUSTUP_TOOLCHAIN=stable-x86_64-pc-windows-gnu`, with MinGW in the `PATH`.

The installers are not signed with a certificate: Windows and macOS warn before
the first start.

## Release it

Raise the version and merge it into `main`:

```bash
cd desktop
npm version minor --no-git-tag-version
```

The workflow [Desktop app](../.github/workflows/desktop.yml) sees that this
version has no release yet, builds the app for Windows and macOS, installs and
starts both, and publishes the installers as `desktop-v<version>`. The links on the
home page always lead to the newest ones. A pull request that changes the app
builds and starts it too, without a release.

The apps that are installed then update themselves. They only take files signed
with the update key, whose public half is in `tauri.conf.json`. The workflow needs
the key as the repository secrets `DESKTOP_UPDATE_KEY` and
`DESKTOP_UPDATE_KEY_PASSWORD`. Keep a copy in a safe place: without it, nobody who has
the app can get an update any more.

## Where things are

| | |
|---|---|
| `src/` | the page: `state/` is what it knows, `pane/` a folder, `around/` what is beside and above it, `settings/` the settings, `look/` the quick look; `find/`, `everywhere/`, `tags/`, `basket/`, `groups/`, `tidy/`, `duplicates/`, `usage/`, `nearby/` and `remote/` are what their names say |
| `src-tauri/src/item.rs`, `scan.rs`, `watch.rs`, `drives.rs` | reading and searching folders, noticing changes in them, and the drives |
| `src-tauri/src/ops/`, `clipboard.rs`, `archive/` | copying, moving, deleting, renaming and undo; files on the clipboard; archives |
| `src-tauri/src/names/`, `usage.rs` | the names of all files on the built-in disks; what takes the room |
| `src-tauri/src/nearby/` | sending files to other computers on the network |
| `src-tauri/src/remote/`, `duplicates.rs` | FTP servers, phones and cameras; files with the same content |
| `src-tauri/src/background.rs`, `finder.rs`, `login.rs`, `win_e.rs`, `run.rs` | the app without a window, the search from everywhere, the start with the system, Win+E, programs from the address |
| `src-tauri/src/shell.rs`, `system_menu.rs`, `speed.rs` | terminal, the menu of Windows, properties and "Open with" of the system; the test of the speed |
| `src-tauri/src/server.rs` | gives the page the bytes of files, over a connection inside the computer with a key that is new on each start |
| `src-tauri/src/parts.rs`, `projects.rs`, `index.rs` | the parts of assemblies |
| `src-tauri/src/properties/` | what files say of themselves |
| `src-tauri/src/send.rs`, `src/drag.ts`, `src/Send.tsx` | dragging files out, and packing assemblies |
| `src-tauri/src/update.rs`, `src/UpdatePage.tsx` | newer versions |
| `src-tauri/src/association.rs` | "Open with" on Windows; on macOS it is in `tauri.macos.conf.json` |

Tests: `cargo test` in `src-tauri`, and `tests/unit/desktop*.test.ts`.
