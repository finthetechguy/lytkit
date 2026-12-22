# Fonts

The `.bcfnt` font file, with the magic `CFNT`. It starts with [the file header](introduction.md#the-file-header), and its sections are called blocks.

| Block | Holds |
|---|---|
| `FINF` | Metrics of the font, and pointers to the other blocks |
| `TGLP` | Glyph pictures |
| `CWDH` | Glyph widths. There can be several |
| `CMAP` | Which glyph each character has. There can be several |

Pointers count from the start of the file, and point just past the 8-byte header of a block. Zero means there is no block.

A font taken from the memory of a console has the address it was loaded at added to every pointer. The place of the `TGLP` block, compared with the pointer in `FINF`, gives that address.

## `FINF`: font info

| Offset | Type | Field |
|---|---|---|
| `08` | `u8` | Font type |
| `09` | `u8` | Line feed: distance from one line to the next |
| `0A` | `u16` | Glyph for characters that the font does not have |
| `0C` | `i8` | Default left space |
| `0D` | `u8` | Default glyph width |
| `0E` | `u8` | Default character width |
| `0F` | `u8` | Encoding: 0 UTF-8, 1 UTF-16, 2 Shift JIS, 3 CP1252 |
| `10` | `u32` | Pointer to `TGLP` |
| `14` | `u32` | Pointer to the first `CWDH` |
| `18` | `u32` | Pointer to the first `CMAP` |
| `1C` | `u8` | Height |
| `1D` | `u8` | Width |
| `1E` | `u8` | Ascent: from the top of a line to the baseline |
| `1F` | `u8` | Reserved |

## `TGLP`: glyph pictures

| Offset | Type | Field |
|---|---|---|
| `08` | `u8` | Cell width |
| `09` | `u8` | Cell height |
| `0A` | `u8` | Baseline inside a cell |
| `0B` | `u8` | Largest character width |
| `0C` | `u32` | Size of one sheet in bytes |
| `10` | `u16` | Number of sheets |
| `12` | `u16` | Pixel format |
| `14` | `u16` | Cells in a row |
| `16` | `u16` | Rows in a sheet |
| `18` | `u16` | Sheet width |
| `1A` | `u16` | Sheet height |
| `1C` | `u32` | Pointer to the sheets |

The sheets start on a multiple of `0x80` in the file and follow each other. A sheet is stored like a [texture](textures.md#tiles), but the formats have other numbers:

| Value | Format | Value | Format |
|---|---|---|---|
| 0 | RGBA8 | 7 | L8 |
| 1 | RGB8 | 8 | A8 |
| 2 | RGBA5551 | 9 | LA4 |
| 3 | RGB565 | 10 | L4 |
| 4 | RGBA4 | 11 | A4 |
| 5 | LA8 | 12 | ETC1 |
| 6 | HILO8 | 13 | ETC1A4 |

Glyphs fill the cells of a sheet row by row, then go on in the next sheet. There is one empty pixel between cells and at the left and top edges:

```text
cells  = cells in a row * rows in a sheet
sheet  = glyph / cells
column = glyph % cells % cells in a row
row    = glyph % cells / cells in a row
x      = column * (cell width + 1) + 1
y      = row * (cell height + 1) + 1
```

## `CWDH`: widths

| Offset | Type | Field |
|---|---|---|
| `08` | `u16` | First glyph |
| `0A` | `u16` | Last glyph |
| `0C` | `u32` | Pointer to the next `CWDH` |
| `10` | | 3 bytes for each glyph from first to last |

The bytes of a glyph:

| Type | Field |
|---|---|
| `i8` | Left space: from the pen to the left edge of the picture |
| `u8` | Glyph width: how much of the cell is drawn |
| `u8` | Character width: how far the pen moves |

A glyph that is in no block has the default widths from `FINF`.

## `CMAP`: character maps

| Offset | Type | Field |
|---|---|---|
| `08` | `u16` | First character |
| `0A` | `u16` | Last character |
| `0C` | `u16` | Method |
| `0E` | `u16` | Reserved |
| `10` | `u32` | Pointer to the next `CMAP` |
| `14` | | Data of the method |

| Method | Data | Glyph of character `c` |
|---|---|---|
| 0 | `u16` first glyph | First glyph + `c` − first character |
| 1 | `u16` for each character | The value for `c` |
| 2 | `u16` count, then pairs of `u16` character and glyph | The glyph paired with `c` |

A glyph of `0xFFFF` means that the font does not have the character. A lookup tries the blocks in order and takes the first glyph it finds. When there is none, it uses the glyph from `FINF`, and draws nothing if that is `0xFFFF` too.

`CWDH` and `CMAP` blocks are filled with zero bytes to a multiple of 4.
