# UniView for desktop

UniView as an app for Windows and macOS: a fast file manager with the UniView
viewer inside. It copies, moves, renames and finds files like any file manager, and
shows what is in CAD models, drawings and documents without the programs they
were made with. The app is written in Rust with [Tauri](https://tauri.app); the
viewer is the one of this repository, from its sources.

## What it does

**Looking at files**

- **Files with their pictures.** Models, drawings and documents show what is in
  them. There are five views: details, list, pictures, columns and a wall of photos,
  each sorted and grouped as you like. Each folder can keep the view it was last shown in.
- **A quick look with Space**: the selected file large over the window, with all
  that the viewer can do, videos and sound with a player, source code and CNC
  programs as text, and what is in an archive. Two selected files are compared:
  text line by line, pictures over each other. A preview can also stay beside the list.
- **Files in tabs**, with everything the viewer can do, and the way to the next
  file in the folder.
- **Properties**: what a file says of itself, such as part number, material,
  designer and custom properties of SolidWorks, Inventor, Solid Edge and
  AutoCAD files, and those of Office and PDF documents, STEP, IGES, glTF,
  mails and photos.
- **Assemblies find their parts** by the paths that they store, see below.

**Finding your way**

- **Tabs and two panes.** Folders open in tabs as files do. A tab can be split into
  two panes, side by side or one above the other, to copy from one to the other or
  to compare them. Tabs can be pinned, moved to a window of their own, and closed
  ones opened again.
- **Search** in a folder and all below it, by words, endings, size, date and kind,
  see below.
- **Find files on this computer at once** (Ctrl+Shift+F). The app keeps the names of all
  files on the built-in disks, on this computer only, and follows their changes. It
  never does that with network drives, and it can be turned off.
- **Colour tags** for files and folders, which stay with them when they are renamed or
  moved in the app. `tag:red` finds them.
- **What takes the room**: a map of a folder or drive, with the largest files in it.
- **A list of all commands** (Ctrl+Shift+P): type a few letters of what you want to
  do, or of a place to go to.

**Working with files**

- **Copy and move** with a panel that shows how far it is, and can pause or cancel.
  If a name is taken, it asks: replace, skip or keep both, for one file or for all.
  A copy that fails or is cancelled leaves no half file, and a move deletes the
  source only after the copy is complete. On request each copy is read again and
  compared.
- **Undo and redo** for what was done to files, such as renaming and moving.
- **Rename many files at once**: find and replace, or a pattern with numbers and
  dates, with the new names shown before anything is changed.
- **Archives open like folders**: `.zip`, `.7z`, `.tar`, `.tar.gz` and `.tgz`. Files in them
  can be looked at and unpacked; changing something inside is not possible. Files and
  folders can be packed into a new `.zip` or `.tar.gz`.
- **A basket** to collect files from several folders, and then copy, move, pack or send
  them together.
- **The menu of Windows** with the commands of other programs, and the window of the
  system for sharing.
- **Files go to other programs** by dragging them there, with the button Send, or
  over the clipboard. An assembly can be packed with all its parts into one ZIP
  file, which is deleted when the app starts again.
- **Open with UniView** from the Explorer and the Finder. A second start hands
  its file to the window that is open. UniView never makes itself the usual
  program for a kind of file; you can, in the settings of the system.

**The app itself**

- **Times in milliseconds.** The app tells how long it took to read a folder or to
  search. In the settings, under Speed, it can test your computer with files of its
  own in a temporary folder.
- **Settings** for the look, the views, tabs, search and copying, with a search for
  them all. They can be saved to a file and used on another computer. All shortcuts
  can be changed there.
- **New versions.** When it starts, the app asks the releases on GitHub for a
  newer version. If there is one, it has to be installed before the app is used;
  the open files come back after it. While the app is open it only shows a message.
  Without a connection, or when an update fails, the app works as it is.

## What happens to your files

The app changes, moves and deletes files only when you tell it to. Looking at a file
never changes it. The app sends nothing about you or your files anywhere, and a file only
to a computer that you choose under Nearby.

- **Delete** moves files to the Recycle Bin (the Trash on a Mac), from where they can be
  taken back.
- **Network drives have no Recycle Bin.** What you delete there is deleted for good,
  for everybody who uses the drive, so the app always asks first. It also asks before
  it moves files on such a drive, as long as you do not turn that off in the settings.
- **Shift+Delete** deletes for good, on every drive. Undo cannot bring such files back.

## Nearby

**Nearby** sends files and folders straight to another computer on the same network that
runs UniView, with no server and no internet. It is off until you turn it on; while it is
off, no port is open and nothing is sent.

While it is on, other devices on your network can see the name you gave this computer,
its public key and the port it listens on, and nothing about you or your files. The first
time you send to a computer, both screens show the same six-digit number, and you
confirm that they match. Before that not even the names of your files go out, because
anyone on the network can choose any name. After that UniView knows the computer by its
key, and one click is enough. The receiver always has to accept, unless they have ticked
"Always accept from this computer".

The connection is encrypted end to end (Noise XX with X25519, ChaCha20-Poly1305 and
BLAKE2s), and every file is checked when it arrives. Nothing is ever overwritten, and a
transfer that is cancelled or breaks leaves nothing behind. Somebody who watches the
network can see that two computers exchange data and how much, but not what.

## Search

Words find all names that have them, in any order. `*` and `?` stand for any letters.
Conditions can be typed with them:

| Type | To find |
|---|---|
| `valve` | names with "valve" in them |
| `*.stp` | names that end with `.stp` |
| `ext:stp,step` | files with one of these endings |
| `size:>10mb`, `size:<1gb` | files that are larger, or smaller |
| `date:today`, `date:week`, `date:month`, `date:year`, `date:2026` | what was changed in that time |
| `kind:folder` | only folders |
| `tag:red` | what has this colour tag, in the open folder |

`flange ext:stp size:>10mb date:month` uses several at once.

## Shortcuts

On a Mac, Command takes the place of Ctrl, and some commands also have the keys that are
usual there, which the menus show. Every command, also one without keys, can get
its own in the settings under Shortcuts.

| Keys | |
|---|---|
| Enter, Ctrl+Enter | open, open in a new tab |
| Space | quick look |
| Ctrl+X, Ctrl+C, Ctrl+V | cut, copy, paste |
| Ctrl+D | duplicate |
| Ctrl+Shift+C | copy the path |
| F2 | rename |
| Delete, Shift+Delete | delete, delete for good |
| Ctrl+Z, Ctrl+Y | undo, redo |
| Ctrl+Shift+N | new folder |
| Ctrl+A, Ctrl+Shift+A, Ctrl+S | select all, the others, those of the same kind |
| Alt+Enter | properties |
| Alt+Left, Alt+Right, Alt+Up, Alt+Home | back, forward, folder above, Home |
| Ctrl+L | type an address |
| Ctrl+F | search |
| Ctrl+Shift+F | find files on this computer |
| Ctrl+Shift+B | put into the basket |
| F5 | read the folder again |
| Ctrl+Shift+1, 2, 3, 4, 5 | details, list, pictures, columns, photos |
| Ctrl+=, Ctrl+- | larger, smaller |
| Ctrl+H | show or hide hidden files |
| Alt+P, Ctrl+B, Ctrl+I | preview, sidebar, properties of the open file |
| Ctrl+T, Ctrl+W, Ctrl+Shift+T | new tab, close it, open the closed one again |
| Ctrl+N | new window |
| Ctrl+Tab, Ctrl+Shift+Tab | next tab, tab before |
| Ctrl+Shift+D, F6 | split into two panes, go to the other pane |
| Shift+F5, Shift+F6 | copy, or move, to the other pane |
| Shift+F2 | compare the two panes |
| Ctrl+O | open files |
| Ctrl+Shift+P | all commands |
| Ctrl+, | settings |
| F11 | full screen |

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
| `src/` | the page: `state/` is what it knows, `pane/` a folder, `around/` what is beside and above it, `settings/` the settings, `look/` the quick look; `find/`, `tags/`, `basket/`, `usage/` and `nearby/` are what their names say |
| `src-tauri/src/item.rs`, `scan.rs`, `watch.rs`, `drives.rs` | reading and searching folders, noticing changes in them, and the drives |
| `src-tauri/src/ops/`, `clipboard.rs`, `archive/` | copying, moving, deleting, renaming and undo; files on the clipboard; archives |
| `src-tauri/src/names/`, `usage.rs` | the names of all files on the built-in disks; what takes the room |
| `src-tauri/src/nearby/` | sending files to other computers on the network |
| `src-tauri/src/shell.rs`, `system_menu.rs`, `speed.rs` | terminal, the menu of Windows, properties and "Open with" of the system; the test of the speed |
| `src-tauri/src/server.rs` | gives the page the bytes of files, over a connection inside the computer with a key that is new on each start |
| `src-tauri/src/parts.rs`, `projects.rs`, `index.rs` | the parts of assemblies |
| `src-tauri/src/properties/` | what files say of themselves |
| `src-tauri/src/send.rs`, `src/drag.ts`, `src/Send.tsx` | dragging files out, and packing assemblies |
| `src-tauri/src/update.rs`, `src/UpdatePage.tsx` | newer versions |
| `src-tauri/src/association.rs` | "Open with" on Windows; on macOS it is in `tauri.macos.conf.json` |

Tests: `cargo test` in `src-tauri`, and `tests/unit/desktop*.test.ts`.
