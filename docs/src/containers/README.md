# Containers

Layout files usually ship together in one [darc](darc.md) archive, which is often [LZ11](lz11.md) or [LZ10](lz10.md) compressed.

The first bytes of a file say which one it is:

| First bytes | Contents |
|---|---|
| `64 61 72 63` (`darc`) | A plain archive |
| `11` | LZ11 data. Decompress it, then look at the first bytes again |
| `10` | LZ10 data. Decompress it, then look at the first bytes again |

A texture starts with pixel data, so its first byte can also be `10` or `11`. Check for the texture footer first.

The file name does not decide this. Names that end in `_LZ.bin` are a habit, not a rule.

An archive normally holds these folders:

| Folder | Files |
|---|---|
| `blyt` | Layouts, `*.bclyt` |
| `anim` | Animations, `*.bclan` |
| `timg` | Textures, `*.bclim` |
| `font` | Fonts, `*.bcfnt` |

Layouts name their textures and fonts by file name without the folder. A lookup compares names without regard to ASCII case. When two files in an archive have the same name, the first one is used.
