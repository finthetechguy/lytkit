# Projects and mods

This chapter shows how to change the archives of a game and run the result on a console or in Azahar.

The examples use an archive named `ui_LZ.bin`. Use a copy of a file from the `romfs` folder of a game that you own.

## Unpack and build

```sh
lytkit unpack ui_LZ.bin -o project
```

The project folder holds:

| Path | Contents |
|---|---|
| `project.toml` | The entry order, alignment, compression and hashes |
| `blyt/*.bclyt.toml` | Layouts |
| `anim/*.bclan.toml` | Animations |
| `timg/*.png` | Textures |
| `originals/` | The archive and every file in the archive, as they were |

Other files keep their format. Edit the files outside `originals/`, then build:

```sh
lytkit build project/project.toml -o out/ui_LZ.bin
```

A file with no changes is copied from `originals/`. A project with no changes gives the same bytes as the input.

`--strict-size` fails the build when a file inside the archive is larger than before. Use this option when a game has a fixed buffer for a file.

A PNG is encoded in the format that `project.toml` gives for the texture. `etc1` and `etc1a4` are lossy, so a changed texture in these formats does not keep every pixel.

## Patch

`patch` changes an archive without a project folder. Replace a whole file:

```sh
lytkit patch ui_LZ.bin --replace blyt/Title.bclyt=Title.bclyt -o out/ui_LZ.bin
```

Several edits can go in a `patch.toml` file. File paths start at the folder of the patch file.

```toml
[[edit]]
type = "set-text"
layout = "Title"
pane = "TextBoxTitle"
text = "Hello"

[[edit]]
type = "recolor"
layout = "Title"
material = "Logo"
white = "#FF6600"

[[edit]]
type = "retexture"
texture = "Logo"
file = "logo.png"

[[edit]]
type = "replace"
path = "anim/Title_In.bclan"
file = "Title_In.bclan"
```

```sh
lytkit patch ui_LZ.bin --patch patch.toml -o out/ui_LZ.bin
```

A colour written without alpha, such as `#FF6600`, keeps the alpha stored in the material.

A `retexture` to a format without colour, such as `la8` or `l8`, prints a warning when the PNG has colour.

`patch` prints the size change of each changed file and of the archive.

## Check names

```sh
lytkit check out/ui_LZ.bin
```

`check` takes an archive or a project. A warning means that a texture, font, group or pane name was not found. `build` and `patch` print the same warnings.

A game can load fonts from outside the archive, and only the `cbf_*` system fonts are known to `check`. A warning for another font of the game can be expected. Compare with the warnings of the unchanged archive.

## Install on a console

This needs a console with Luma3DS.

1. Hold `Select` while the console starts, and turn on `Enable game patching`.
2. Find the title ID of the game: 16 hex digits, such as `0004000000000000`.
3. On the SD card, make the folder `/luma/titles/<titleID>/romfs/`.
4. Copy the built archive into the folder, with the same path and name as in the `romfs` of the game. An archive from `romfs:/layout/ui_LZ.bin` goes to `/luma/titles/<titleID>/romfs/layout/ui_LZ.bin`.
5. Start the game.

Delete the file to remove the mod.

## Install in Azahar

1. Right-click the game in the game list and open the mods folder. The folder is `load/mods/<titleID>/` inside the Azahar user folder.
2. Copy the built archive to `romfs/` in that folder, with the same path as above.
3. Start the game.

Test a mod in Azahar first, then on the console.
