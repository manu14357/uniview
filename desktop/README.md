# UniView for desktop

UniView as an app for Windows and macOS: a file manager that shows what is in
CAD models, drawings and documents, without the programs they were made with.
The app is written in Rust with [Tauri](https://tauri.app); the viewer is the
one of this repository, from its sources.

- **Files with their pictures.** Folders as pictures or as a list, with filters
  for models, drawings, documents, tables, images and text, and a search that
  can include the folders below. A preview and all properties of the selected
  file are beside the list.
- **Files in tabs**, with everything the viewer can do, and the way to the next
  file in the folder.
- **Open with UniView** from the Explorer and the Finder. A second start hands
  its file to the window that is open. UniView never makes itself the usual
  program for a kind of file; you can, in the settings of the system.
- **Assemblies find their parts** by the paths that they store, see below.
- **Files go to other programs** by dragging them there: from the list, from a tab,
  or with the button Send. The other program gets a copy. An assembly can be packed
  with all its parts into one ZIP file, which is deleted when the app starts again.
- **Properties**: what a file says of itself, such as part number, material,
  designer and custom properties of SolidWorks, Inventor, Solid Edge and
  AutoCAD files, and those of Office and PDF documents, STEP, IGES, glTF,
  mails and photos.

- **New versions.** When it starts, the app asks the releases on GitHub for a
  newer version. If there is one, it has to be installed before the app is used;
  the open files come back after it. While the app is open it only shows a message.
  Without a connection, or when an update fails, the app works as it is.

The app only reads. It never changes, moves or deletes a file, and sends nothing
about you or your files anywhere.

## How an assembly finds its parts

An assembly stores the full paths of the computer that saved it. The app looks,
in this order and without searching folders:

1. at the stored path, also through a network drive (`W:\job` can be
   `\\server\work\job`);
2. for the stored folders under each folder above the assembly, under the
   folders that an Inventor project file (`.ipj`) there names, such as the
   Content Center, and on the drives of the computer: `W:\job\Parts\bolt.ipt` is
   found as `A:\Archive\job\Parts\bolt.ipt`;
3. where other parts of the same project have moved to;
4. beside the assembly, by the name alone.

For parts that are in none of these places there is a button that searches all
drives. It keeps the names and places of the CAD files, on this computer, so that
the next search is quick. Parts that were found by their name alone are marked,
as another file can have the same name.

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
| `src/` | the page: files, tabs, properties, settings |
| `src-tauri/src/server.rs` | gives the page the bytes of files, over a connection inside the computer with a key that is new on each start |
| `src-tauri/src/parts.rs`, `projects.rs`, `index.rs` | the parts of assemblies |
| `src-tauri/src/properties/` | what files say of themselves |
| `src-tauri/src/send.rs`, `src/drag.ts`, `src/Send.tsx` | dragging files out, and packing assemblies |
| `src-tauri/src/update.rs`, `src/UpdatePage.tsx` | newer versions |
| `src-tauri/src/association.rs` | "Open with" on Windows; on macOS it is in `tauri.macos.conf.json` |

Tests: `cargo test` in `src-tauri`, and `tests/unit/desktop.test.ts`.
