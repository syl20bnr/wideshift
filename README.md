<p align="center">
  <img src="brand/wideshift.svg" width="100%" alt="WideShift. Work wide. Game focused.">
</p>

<h3 align="center">One button. Your ultrawide is ready for the game.</h3>

<p align="center">
  WideShift switches your resolution and audio, clears the desktop,<br>
  and puts it all back when you’re done.
</p>

<p align="center">
  <a href="https://github.com/syl20bnr/wideshift/releases/latest"><strong>Download for Windows 11</strong></a> &nbsp;·&nbsp;
  <a href="#get-started">Get started</a> &nbsp;·&nbsp;
  <a href="CHANGELOG.md">Changelog</a>
</p>

<p align="center">
  <img src="brand/switch.webp" width="540" alt="Animation: a click on Enter Gaming Mode starts a countdown from 3 while the sides of an ultrawide monitor close in, until it shows Game on.">
</p>

## Your loadout

Pick what Gaming Mode does. Everything is optional.

- **Resolution.** Play in 16:9 at the center of your ultrawide.
- **Audio output.** Jump to your headset.
- **Clean screen.** Hide the taskbar and desktop icons, go black, minimize every window.

**Return to Desktop** brings back your resolution, audio, taskbar, icons and wallpaper. Minimized windows stay minimized.

## Get started

1. **[Download](https://github.com/syl20bnr/wideshift/releases/latest)** `WideShift-windows-x86_64-setup.exe` and run it. It needs no administrator rights. `WideShift-windows-x86_64.exe` runs without installing.
2. **Choose** your gaming resolution and loadout.
3. **Hit Enter Gaming Mode** and ride the countdown.

WideShift lives in the system tray. Double-click its icon to open it, or right-click to switch modes and change your loadout. It checks for new releases and updates itself when you say so.

> [!TIP]
> Coming from Borderless Gaming Desktop? Quit it, then start WideShift. Your settings come along.

## Build

You need Windows 11, [Rust](https://rustup.rs) and access to [Ueye](https://github.com/tracel-ai/ueye), a private UI toolkit.

```powershell
cargo xtask run      # build and launch
cargo test           # run the tests
cargo xtask assets   # regenerate icons and sounds
cargo xtask notices  # list the licenses of all dependencies
```

<details>
<summary>Publish a release</summary>

1. Set the version in `crates/wideshift/Cargo.toml` and describe it in `CHANGELOG.md`.
2. Run `cargo xtask sponsors` to update the sponsors in the settings.
3. Push a matching tag, such as `v4.1.1`.

The workflow needs the `UEYE_READ_TOKEN` secret: a fine-grained token with read-only Contents access to `tracel-ai/ueye`. Set `WINDOWS_PFX_BASE64` and `WINDOWS_PFX_PASSWORD` as well to sign the app and its installer.

</details>

## License

Copyright © 2026 Sylvain Benner. WideShift is free software under [GPL-3.0-or-later](LICENSE). The software and fonts in it keep [their own licenses](THIRD-PARTY-NOTICES.txt).

If WideShift makes your game nights better, you can [sponsor it](https://github.com/sponsors/syl20bnr).
