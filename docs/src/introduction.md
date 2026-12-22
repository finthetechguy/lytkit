# Introduction

This book describes the layout file formats that lytkit reads and writes, and how layouts behave when they play and render.

Each chapter describes behaviour: what the bytes mean, and what a reader, writer or renderer must do with them.

| File | Magic | Holds | Chapter |
|---|---|---|---|
| `*.arc`, `*_LZ.bin` | `darc`, or `0x10` or `0x11` when compressed | Every file of a layout | [Containers](containers/index.md) |
| `*.bclyt` | `CLYT` | Panes, materials and groups | [Layouts](layouts.md) |
| `*.bclan` | `CLAN` | Curves that move panes and materials | [Animations](animations.md) |
| `*.bclim` | `CLIM` | One texture | [Textures](textures.md) |
| `*.bcfnt` | `CFNT` | Glyphs, widths and character maps | [Fonts](fonts.md) |

## Conventions

- Files are little-endian. A byte order mark in each header says so, and a reader must follow it.
- `u8`, `u16` and `u32` are unsigned integers, `i8`, `i16` and `i32` are signed ones, and `f32` is a 32-bit float.
- `rgba` is four bytes in red, green, blue, alpha order.
- `vec2` and `vec3` are two and three `f32` values.
- `name[n]` is a name in a field of `n` bytes, filled with zero bytes.
- A string ends with a zero byte, unless the text says otherwise.
- Offsets in tables are in hexadecimal. Unknown and reserved fields are normally zero, and an editor must keep them.

## The file header

Layouts, animations and fonts start with this header. Textures have it near the end of the file.

| Offset | Type | Field |
|---|---|---|
| `00` | `u8[4]` | Magic |
| `04` | `u16` | Byte order mark, `0xFEFF`: the bytes `FF FE` mean little-endian |
| `06` | `u16` | Header size, `0x14` |
| `08` | `u32` | Version: `0x02020000`, or `0x03000000` for fonts |
| `0C` | `u32` | File size |
| `10` | `u16` | Number of sections |
| `12` | `u16` | Reserved |

The sections follow the header with no gaps. Each one starts with 8 bytes:

| Offset | Type | Field |
|---|---|---|
| `00` | `u8[4]` | Section magic |
| `04` | `u32` | Section size, with these 8 bytes |

In this book, offsets inside a section count from the start of its header, so the first field of a section is at `08`. Section sizes are multiples of 4.

A reader steps from section to section by size. A section with an unknown magic is kept as raw bytes.
