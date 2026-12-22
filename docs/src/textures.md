# Textures

The `.bclim` texture file, with the magic `CLIM`. The image comes first, and the header is in the last `0x28` bytes of the file.

## Footer

| Offset | Type | Field |
|---|---|---|
| `00` | | [The file header](introduction.md#the-file-header), with one section |
| `14` | `u8[4]` | `imag` |
| `18` | `u32` | `0x10` |
| `1C` | `u16` | Width |
| `1E` | `u16` | Height |
| `20` | `u32` | Pixel format |
| `24` | `u32` | Size of the image in bytes |

The size after `imag` counts the 16 bytes from the size field to the end. It leaves out the magic, unlike the size of other sections.

## Stored size

The image is stored larger than its width and height say. Each side is the next power of two, and at least 8. For ETC1 it is at least 16. The picture is at the top left, and the rest is padding.

A 100×40 texture is stored as 128×64.

## Pixel formats

| Value | Format | Bits per pixel | Contents |
|---|---|---|---|
| 0 | L8 | 8 | Luminance |
| 1 | A8 | 8 | Alpha |
| 2 | LA4 | 8 | Luminance in the high 4 bits, alpha in the low 4 |
| 3 | LA8 | 16 | Alpha byte, then luminance byte |
| 4 | HILO8 | 16 | Green byte, then red byte |
| 5 | RGB565 | 16 | Red in the high bits |
| 6 | RGB8 | 24 | Blue, green, red bytes |
| 7 | RGBA5551 | 16 | Red in the high bits, alpha in the lowest bit |
| 8 | RGBA4 | 16 | Red in the high bits, alpha in the low 4 bits |
| 9 | RGBA8 | 32 | Alpha, blue, green, red bytes |
| 10 | ETC1 | 4 | Compressed colour |
| 11 | ETC1A4 | 8 | Compressed colour with 4-bit alpha |
| 12 | L4 | 4 | Luminance |
| 13 | A4 | 4 | Alpha |

16-bit pixels are little-endian. Channels grow to 8 bits by repeating their high bits: a 4-bit `v` becomes `v << 4 | v`, a 5-bit one `v << 3 | v >> 2`, and a 6-bit one `v << 2 | v >> 4`. The 1-bit alpha is 0 or 255.

Luminance gives red, green and blue the same value. Formats without alpha are opaque. When an A8 or A4 texture is turned into a picture file, its colour is white. A renderer sees it as black, as the [Rendering](rendering.md#textures) chapter says.

## Tiles

The image is cut into tiles of 8×8 pixels. Tiles go from left to right, then from top to bottom. The first row of the first tile is the top row of the picture.

Inside a tile, pixels are in Morton order. The position of a pixel takes its bits in turn from X and Y:

```text
position bit  5  4  3  2  1  0
comes from   y2 x2 y1 x1 y0 x0
```

The first four pixels are therefore (0, 0), (1, 0), (0, 1), (1, 1).

Formats with 4 bits per pixel put the first of two pixels in the low half of the byte.

## ETC1

ETC1 images have the same 8×8 tiles. Each tile holds four blocks of 4×4 pixels: top left, top right, bottom left, bottom right. A block is one little-endian 64-bit word. In ETC1A4, a 64-bit alpha word comes before each colour word.

In both words, pixel `i` of a block is in column `i / 4` and row `i % 4`. The alpha of pixel `i` is in bits `4i` to `4i + 3`.

The bits of a colour word:

| Bits | Field |
|---|---|
| 56–63, 48–55, 40–47 | Red, green and blue base colours |
| 37–39 | Table of the first half |
| 34–36 | Table of the second half |
| 33 | Difference mode |
| 32 | Split: 0 left and right halves, 1 top and bottom halves |
| 16–31 | High bit of the index of pixel 0 to 15 |
| 0–15 | Low bit of the index of pixel 0 to 15 |

Each half has its own base colour. Without difference mode, the high 4 bits of each colour byte are for the first half and the low 4 bits for the second. With it, the high 5 bits are the first half's colour, and the low 3 bits are a signed difference, −4 to 3, that gives the second half's 5-bit colour.

The index of a pixel picks a value from the table of its half. That value is added to red, green and blue, and each is clamped to 0–255.

| Table | Index 0 | Index 1 | Index 2 | Index 3 |
|---|---|---|---|---|
| 0 | 2 | 8 | −2 | −8 |
| 1 | 5 | 17 | −5 | −17 |
| 2 | 9 | 29 | −9 | −29 |
| 3 | 13 | 42 | −13 | −42 |
| 4 | 18 | 60 | −18 | −60 |
| 5 | 24 | 80 | −24 | −80 |
| 6 | 33 | 106 | −33 | −106 |
| 7 | 47 | 183 | −47 | −183 |
