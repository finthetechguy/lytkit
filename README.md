# lytkit

A toolkit for NintendoWare-format layout files. It can read, draw, convert and edit the `.bclyt` and `.bflyt` layouts found in 3DS and Wii U software, along with their animations, textures, fonts and archives.

[Editor in the browser](https://finthetechguy.github.io/lytkit/) · [Wiki](https://github.com/finthetechguy/lytkit/wiki) · [Getting started](https://github.com/finthetechguy/lytkit/wiki/Setup-Overview) · [File formats](https://github.com/finthetechguy/lytkit/wiki/Formats-Overview)

## Features

- **Edit** layouts by hand in a window or in the browser, with undo and animation playback.
- **Inspect** layouts, animations, textures, fonts and archives.
- **Render** layouts to PNG, posed by animations if asked.
- **Convert** supported 3DS/Wii U layouts and animations to and from TOML, 3DS/Wii U textures to and from PNG, and 3DS/Wii U font sheets to PNG.
- **Build** an archive from a project folder, **unpack** an archive into a project, or **patch** files of an existing archive.
- **Embed (Library)** the layout runtime and software renderer in a Rust or C program. Core crates are `no_std`.

## Supported consoles

| Console | Files | Read and write | Render | Build, unpack and patch |
|---|---|---|---|---|
| 3DS | `.bclyt`, `.bclan`, `.bclim`, `.bcfnt`, `.arc` … | yes | yes | yes |
| Wii U | `.bflyt`, `.bflan`, `.bflim`, `.bffnt`, `.szs` … | yes | yes | yes |
| Switch | `.bflyt`, `.bflan`, `.bntx`, `.bffnt` … | not yet | not yet | not yet |

lytkit reads and writes darc and SARC archives and supports LZ10, LZ11, BLZ and Yaz0 compression. Switch support is planned.

## Install

Prebuilt binaries for Windows, macOS and Linux are on the [releases page](https://github.com/finthetechguy/lytkit/releases).

To build from source (Rust 1.88 or newer):

```sh
cargo install --git https://github.com/finthetechguy/lytkit lytkit-cli
```

The editor needs Rust 1.95 or newer:

```sh
cargo install --git https://github.com/finthetechguy/lytkit lytkit-editor
```

## Editor

Open <https://finthetechguy.github.io/lytkit/> and drop in an archive, or try the sample. Files stay in the browser and are never uploaded. The desktop version is `lytkit-editor`, which also takes an archive to open: `lytkit-editor ui_LZ.bin`.

- Move and resize panes on the picture, and change position, text, fonts, colours, materials and groups.
- Swap textures from PNG files.
- Play animations on the layout. Animation curves cannot be edited yet.
- Saving keeps every file that was not changed byte for byte.

See the [editor page](https://github.com/finthetechguy/lytkit/wiki/Tools-Editor) of the wiki.

## Command line

Run `lytkit help <command>` for help with each command.

### Inspect

```sh
lytkit info ui_LZ.bin                 # summary of any supported file
lytkit list ui_LZ.bin                 # every file in an archive with its size
lytkit tree ui_LZ.bin Title           # pane tree with pane kinds and materials
lytkit extract ui_LZ.bin -o files/    # write each stored file on its own
lytkit textures list ui_LZ.bin        # size and format of each texture
lytkit check ui_LZ.bin                # names that point at nothing
```

### Render

```sh
lytkit render ui_LZ.bin Title -o title.png
lytkit render ui_LZ.bin Title --anim Title_In --frame 10 -o title.png
lytkit render ui_LZ.bin Title --anim Title_In --frames 0..=30 -o title.png   # title_<frame>.png
lytkit render ui_LZ.bin Title --screen bottom -o title.png
lytkit render Menu.arc Menu --screen tv --resource Shared.arc -o menu.png
```

Use `--bind` to select animation targets and `--bounds` to outline bounding panes. For Wii U, use `--screen tv` or `--screen drc` and add shared resources with `--resource`. For 3DS hardware rounding, use `--console-rounding`.

Fonts that are not in the archive, such as the system font, have to be given with `--font NAME=path`. Try this first if text is missing.

### Edit

```sh
lytkit set-text ui_LZ.bin Title T_Title "Hello, world!" -o out/ui_LZ.bin
lytkit recolor ui_LZ.bin Title Logo --white '#FF6600' -o out/ui_LZ.bin
lytkit retexture ui_LZ.bin Logo=logo.png -o out/ui_LZ.bin
```

Without `-o`, these commands overwrite the input archive.

### Convert

```sh
lytkit textures decode ui_LZ.bin -o png/                   # every texture to PNG
lytkit textures encode logo.png --format rgba8 -o Logo.bclim
lytkit font menu.bcfnt -o font/                            # glyph sheets and character list
lytkit compress ui.arc -o ui_LZ.bin                        # LZ11, or LZ10 with `--lz10`
lytkit compress Menu.sarc --yaz0 -o Menu.szs
lytkit decompress ui_LZ.bin -o ui.arc
```

### Build, unpack and patch

```sh
lytkit unpack ui_LZ.bin -o project/
lytkit build project/project.toml -o out/ui_LZ.bin
lytkit patch ui_LZ.bin --replace blyt/Title.bclyt=Title.bclyt -o out/ui_LZ.bin
```

- `unpack` keeps the original files and converts supported 3DS layouts and animations to TOML and textures to PNG.
- `build` reads a `project.toml` manifest. A project with no changes gives the same bytes as the input. `--strict-size` rejects growth of individual members, for software that loads files into fixed-size memory.
- `patch` changes an archive without a project folder. A `patch.toml` file can list many changes at once.

See the wiki for [3DS projects and mods](https://github.com/finthetechguy/lytkit/wiki/Setup-Modding) and [editing a Wii U layout and testing in Cemu](https://github.com/finthetechguy/lytkit/wiki/Setup-Wii-U).

## Library

Each sub-system has a crate.

| Crate | What it does | `no_std` |
|---|---|---|
| [`lytkit-format`](crates/format) | Read and write layout, animation, texture and font files | yes |
| [`lytkit-archive`](crates/archive) | darc and SARC archives, LZ10, LZ11, BLZ and Yaz0 | yes |
| [`lytkit-texture`](crates/texture) | 3DS and Wii U texture conversion | yes |
| [`lytkit-runtime`](crates/runtime) | Pane state, animation, text, buttons and stereo | yes |
| [`lytkit-render`](crates/render) | Software renderer | yes |
| [`lytkit-convert`](crates/convert) | TOML and PNG conversion | no |
| [`lytkit-build`](crates/build) | Build, unpack and patch whole archives | no |
| [`lytkit-session`](crates/session) | An open archive with edits, undo and previews | no |
| [`lytkit-ffi`](crates/ffi) | C interface to the runtime and renderer | no |
| [`lytkit-cli`](crates/cli) | The CLI `lytkit` command | no |

```rust
use lytkit_render::{Target, render};
use lytkit_runtime::{Binding, DarcAccessor, Layout, PlayMode, Resources};

let resources = Resources::new(DarcAccessor::read(&std::fs::read("ui_LZ.bin")?)?);
let mut layout = Layout::create(&resources, "Title")?;
layout.find_text_box_mut("T_Title").ok_or("no such text box")?.set_text("Ready");

// Play an animation to its end, one update for each frame.
let show = layout.create_animation(&resources, "Title_In", &Binding::default())?;
layout.animation_mut(show).ok_or("no such animation")?.play_mode(PlayMode::Once);
while !layout.update(1.0).contains(&show) {}

// RGBA8 pixels, read with `target.pixels()`.
layout.calculate();
let mut target = Target::new(400, 240);
render(&layout, &resources, &mut target);
```

### C

`lytkit-ffi` builds a static and a shared library, with the header at [`crates/ffi/include/lytkit.h`](crates/ffi/include/lytkit.h). [`examples/c/render.c`](examples/c/render.c) loads an archive and renders a posed layout; `cargo xtask c-example` builds and runs it.

## Notes

lytkit is not affiliated with or endorsed by Nintendo. Nintendo, NintendoWare, Nintendo 3DS, Wii U and Nintendo Switch are trademarks of Nintendo.

No Nintendo assets are provided with lytkit, you must dump files from your own games and applications.

## Licence

[MIT](LICENSE).
