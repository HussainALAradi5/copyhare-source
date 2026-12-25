<div align="center">

<img src="ui/src/assets/emblem.svg" alt="" width="96">

# CopyHare: source code

CopyHare is a Windows program that takes over copy and paste.<br>
It copies big folders faster, shows you what is happening, and goes on by itself when a cable was pulled out.

**[Download the program](https://github.com/HussainALAradi5/copyhare/releases/latest)** · [How it works](#how-it-works) · [Built with](#built-with) · [Layout](#layout) · [Run it](#run-it) · [Help](#help)

</div>

## About

This is the code, for reading. To use CopyHare, go to the [download page](https://github.com/HussainALAradi5/copyhare); it also explains every feature.

## Pictures

**The copy window.** It takes the place of the Windows copy window.

![The small copy window during a copy](https://raw.githubusercontent.com/HussainALAradi5/copyhare/main/pictures/copySmall-light.png)

**Several copies at once.** Each copy has its own line, here in the dark look.

![The copy window with two copies](https://raw.githubusercontent.com/HussainALAradi5/copyhare/main/pictures/copyLanes-dark.png)

## How it works

| Part | What is interesting |
| --- | --- |
| **Many files together** | Windows sends files to an Android device one after the other. CopyHare packs them into a few continuous tar streams over ADB |
| **Copy and paste in Explorer** | Takes over Ctrl+V and right-click Paste and hides the Windows copy window, without administrator rights |
| **Nothing gets lost** | Tests kill the program in the middle of copies and moves and check every file. A move deletes the original only after its copy was checked |
| **Rules apart from the window** | Everything that decides something is in its own Rust crate, without Tauri and with its own tests |

## Built with

| For | Tools |
| --- | --- |
| **Core** | Rust, the Windows API, SQLite, ADB |
| **App and installer** | Tauri 2 |
| **Interface** | React 19, TypeScript, Vite, Tailwind CSS 4, Motion |
| **Tests** | `cargo test`, Vitest, Testing Library, axe-core |

## Layout

| Folder or file | What is in it |
| --- | --- |
| [`core/`](core) | Every rule, in the crate `copyhare-core` |
| [`src-tauri/`](src-tauri) | The program: commands, windows, tray, installer |
| [`ui/`](ui) | The interface |
| [`tools/`](tools) | Scripts for releases and icons |
| [`CODEMAP.md`](CODEMAP.md) | What is where, in detail |

Comments that name `copyhare-docs` point to the specification, which is not public.

## Run it

You need Windows, Rust, Node.js, and the Microsoft C++ build tools.

Get the packages first:

```text
npm install
npm --prefix ui install
```

| Command | What it does |
| --- | --- |
| `npm run dev` | Starts the program and reloads it after each change |
| `npm run build` | Makes the program and its installer |
| `cargo test --workspace` | Tests the core |
| `npm --prefix ui test` | Tests the interface |

## Help

Something does not work, or you have an idea? [Write it on the download page](https://github.com/HussainALAradi5/copyhare/issues).

## Terms

Copyright (c) 2026 Hussain ALAradi. You may read the code. It is not under a free license. The program is free to use under its [terms](src-tauri/resources/terms.txt).

Android is a trademark of Google LLC, Windows is a trademark of the Microsoft group of companies. CopyHare is not connected with them.
