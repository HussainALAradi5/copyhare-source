# CopyHare

Fast copy and paste for Windows, made for folders with many small files: to and from Android devices, USB sticks, and drives. CopyHare is **only for Windows** (64-bit).

**[Download CopyHare](https://github.com/HussainALAradi5/copyhare/releases/latest)** · [What it does, with pictures](https://github.com/HussainALAradi5/copyhare)

## What is interesting in here

- **One stream instead of one file at a time.** Windows sends files to an Android device one by one. CopyHare packs them into a few continuous tar streams over ADB: 183,018 files (50.5 GB) took 25.5 minutes over USB 2.0, measured on one device.
- **Takes over Ctrl+V and right-click Paste in Explorer**, and hides the Windows copy window, without administrator rights.
- **Survives a pulled cable and a killed process.** The tests kill the program in the middle of copies and moves and check that nothing is lost. A move deletes an original only after its copy was checked.
- **Rules apart from the window.** Everything that decides something is in a Rust crate without Tauri, with its own tests.

## Built with

Rust, Tauri 2, the Windows API, SQLite, and ADB; React 19, TypeScript, Vite, Tailwind 4, and Motion for the interface. Tests: `cargo test`, Vitest, Testing Library, and axe-core.

## Layout

```text
core/          crate copyhare-core: every rule, no Tauri
src-tauri/     crate copyhare: thin commands, windows, tray, installer
ui/            the interface
tools/         release and icon scripts
CODEMAP.md     what is where
```

Comments that name `copyhare-docs` point to the specification, which is not public.

## Run

Needs Windows, Rust, Node.js, and the Microsoft C++ build tools.

```text
npm install
npm --prefix ui install
npm run dev                  the app with live reload
npm run build                release build and installer
cargo test --workspace       tests of the core
npm --prefix ui test         tests of the interface
```

## Terms

Copyright (c) 2026 Hussain ALAradi. You may read the code. The program is free to use under its [terms](src-tauri/resources/terms.txt).
