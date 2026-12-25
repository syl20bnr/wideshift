# Assets

These files are generated. Change the drawings in [`brand`](../../../brand) or
the synthesizer in `xtask/src/commands/assets/sound.rs`, then run:

```sh
cargo xtask assets
```

| Files | Source |
| --- | --- |
| `app.png`, `app.ico` | `brand/icon.svg`, and `brand/tray.svg` below 32 px |
| `tray-*.png` | `brand/tray.svg` in the color of each mode |
| `*.wav` | 192 kHz supersaws, mixed to 48 kHz 16-bit stereo with linked compression at −19.5 LUFS integrated |
