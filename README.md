# KittyKey

A tiny desktop pet for Windows that sits on top of your windows and types when you do.

**[Download the latest installer](https://github.com/07prajwal2000/kittykey/releases/latest/download/KittyKey-Setup.exe)** (Windows 10 or 11, 64-bit)

<p align="center"><img src="art/gif/typing.gif" width="300" alt="The kitty typing along, with the typed text scrolling in a bubble above it, then napping"></p>

One exe of about 700 KB, written in Rust on plain Win32. No runtime, no admin rights, no network code.

## Characters

<table>
<tr><td align="center"><img src="art/gif/kitty.gif" width="140" alt="Kitty typing and playing its idle animations"><br>Kitty</td><td align="center"><img src="art/gif/puppy.gif" width="140" alt="Puppy typing and playing its idle animations"><br>Puppy</td><td align="center"><img src="art/gif/bunny.gif" width="140" alt="Bunny typing and playing its idle animations"><br>Bunny</td><td align="center"><img src="art/gif/panda.gif" width="140" alt="Panda typing and playing its idle animations"><br>Panda</td></tr>
<tr><td align="center"><img src="art/gif/frog.gif" width="140" alt="Frog typing and playing its idle animations"><br>Frog</td><td align="center"><img src="art/gif/cyclops.gif" width="140" alt="Cyclops alien typing and playing its idle animations"><br>Cyclops alien</td><td align="center"><img src="art/gif/tentacle.gif" width="140" alt="Tentacle alien typing and playing its idle animations"><br>Tentacle alien</td><td align="center"><img src="art/gif/clawd.gif" width="140" alt="Clawd typing and playing its idle animations"><br>Clawd</td></tr>
</table>

<p align="center"><img src="art/desktop.png" width="640" alt="The bunny sitting in the corner of a terminal window"></p>

## Features

- **Eight characters:** kitty, puppy, bunny, panda, frog, a one-eyed alien, a tentacle alien and Clawd.
- **Paws follow your keys:** left side of the keyboard, left paw; right side, right paw; space, both.
- **Typed-text bubble:** shows what you type in colourful letters and scrolls when it gets long. Optional.
- **Idle animations:** glances, hops, stretches, a signature move each, and a nap after a minute.
- **Three sizes**, scaled for your display.
- **Dark mode:** a bright edge keeps the character visible on dark desktops.
- **Stays out of the way:** never takes focus, and uses no timers while hidden.

## Using it

- **Move it:** drag the character anywhere. The spot is remembered.
- **Menu:** right-click the character, or click the tray icon, to show or hide it, change character or size, turn typed text on or off, set the shortcut, start with Windows, or quit.
- **Show or hide:** <kbd>Ctrl</kbd>+<kbd>Alt</kbd>+<kbd>K</kbd>. Change or disable it in *Shortcut settings*.

## Privacy

KittyKey has to see key presses to move the paws. They are never written to disk, logged or sent anywhere. The bubble keeps at most the last 64 characters in memory and wipes them about 3 seconds after you stop typing, or when you press Enter or switch windows.

**Passwords can appear in the bubble.** Windows does not tell other apps when a browser, terminal or most modern apps are asking for a password; only classic Windows password boxes are recognised. Turn off *Show typed text* before sharing your screen or typing secrets.

## Limits

- It does not react while a window running as administrator has focus.
- It is not visible over games in exclusive fullscreen.
- The bubble does not support input methods such as Japanese or Chinese, and shows accents typed with dead keys as plain letters or not at all.
- The exe is unsigned, so SmartScreen or antivirus software may warn about it or quarantine it. Microsoft Defender flagged one test build that was set to start with Windows (`Behavior:Win32/Persistence.A!ml`, a machine-learning detection).

## Mac and Linux

KittyKey is Windows-only for now. If you would like it on Mac or Linux, [open an issue](https://github.com/07prajwal2000/kittykey/issues) so I can see the demand, or send a pull request if you want to build it.

The art, font and animation logic (`src/logic.rs`) can be reused. The window, key input, tray, menu and settings are plain Win32 and need a version for each system. On Linux, Wayland limits reading keys globally and staying on top, so X11 is the easier start.

## Building from source

You need:

- [Rust](https://rustup.rs) with the `x86_64-pc-windows-gnu` toolchain
- `windres`, for example from [w64devkit](https://github.com/skeeto/w64devkit)

Point `WINDRES` at it instead of adding w64devkit to `PATH`, where its `gcc` would break Rust's linking:

```powershell
$env:WINDRES = "C:\path\to\w64devkit\bin\windres.exe"
cargo build --release
cargo test
```

The result is `target\release\kittykey.exe`. `kittykey.exe --quit` closes a running copy.

To build the installer, run [Inno Setup](https://jrsoftware.org/isinfo.php) on the script. It writes `dist\KittyKey-Setup.exe`, which asks where to install and whether to start with Windows, and needs no admin rights:

```powershell
ISCC.exe installer\kittykey.iss
```

The art is generated by `python art/build.py` (needs Chrome and ImageMagick) into `art/out`; the app embeds the copies in `assets/png`.

## License

[MIT](LICENSE), except for Clawd. Clawd is the Claude Code mascot and belongs to Anthropic. He appears here as unofficial fan art: this project is not affiliated with or endorsed by Anthropic, and the MIT license does not cover the character or his images (`clawd*`).

The embedded [Fredoka](https://github.com/hafontia/Fredoka-One) font is under the [SIL Open Font License](assets/font/OFL.txt).
