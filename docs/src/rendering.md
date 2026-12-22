# Rendering

How the panes of a layout become pixels. All colours are 8 bits per channel, and every step below rounds to a whole number again.

## Order

Panes are drawn in tree order: a pane, then its children in file order. Later panes cover earlier ones. There is no depth test.

Only pictures, text boxes and windows are drawn. Each is made of rectangles.

## Rectangles

The matrix of the pane turns the four corners of a rectangle into screen points. A layout point (`x`, `y`) is at pixel `width / 2 + x`, `height / 2 - y`.

A rectangle is two triangles that share the diagonal from the top left to the bottom right. This shows when the four corner colours differ, since each triangle blends only its own three corners.

A pixel is covered when its centre is inside a triangle. When the centre is exactly on an edge, only a top or left edge covers it, so two triangles never draw a shared pixel twice. Edges are not smoothed.

Colours and texture coordinates change evenly between the corners. The alpha of each corner is multiplied by the global alpha of the pane first. The console drops the fraction of a blended corner colour, and emulators round it to the nearest value.

## Textures

A texture is sampled with its [padding](textures.md#stored-size). A coordinate of 1 is the edge of the picture, not of the stored image:

```text
x = u * picture width
y = v * picture height
```

Wrapping happens at the stored size. For a texture whose sides are not powers of two, repeat and mirror therefore show the padding too.

| Wrap | Outside the image |
|---|---|
| Clamp | The pixel at the edge |
| Repeat | The image again |
| Mirror | The image again, every second copy flipped |

The nearest filter takes the pixel that the point is in. The linear filter mixes the four pixels whose centres are around the point. Its weights have 8 bits: the position between two pixels is cut to a multiple of 1/256, counted from the left and from the *bottom* of the stored image. The console reads 2/256 of a pixel lower in both directions.

A material has one filter for enlarged and one for shrunk textures. The texture counts as enlarged when one step on the screen moves by at most one texture pixel, along both axes.

| Format | The renderer reads |
|---|---|
| Formats with colour or luminance | The colours in the [Textures](textures.md#pixel-formats) chapter |
| A8, A4 | Black, with the alpha |

A texture that is missing reads as 0 in every channel.

### Texture transform

A transform changes the coordinates of a pane before sampling. It scales and rotates about the middle of the texture, then moves:

```text
u' = cos(r) * scaleS * (u - 0.5) - sin(r) * scaleT * (v - 0.5) + 0.5 + translateS
v' = sin(r) * scaleS * (u - 0.5) + cos(r) * scaleT * (v - 0.5) + 0.5 + translateT
```

Each texture map has its own transform and picks one of the pane's coordinate sets. A set that the pane does not have covers the texture once.

## TEV

The TEV mixes textures and colours in up to six stages. The output of the last one is the colour of the pixel. A `mat1` material can hold seven stages, and the seventh is not used.

Each stage combines three inputs for the colour and three for the alpha.

| Source | Input |
|---|---|
| 0, 1, 2 | Texture map 0, 1, 2 |
| 4 | The constant of the stage |
| 5 | The corner colour |
| 6 | The output of the stage before. 0 in the first stage |
| 7 | The combiner buffer |

The constant of a stage is a colour of the material. 0 is black, 1 is white, and 2 to 6 are the TEV constants 0 to 4. Colour and alpha pick theirs separately.

| Operand | In the colour combiner | In the alpha combiner |
|---|---|---|
| 0 | Colour | Alpha |
| 1 | 1 − colour | 1 − alpha |
| 2 | Alpha | Red |
| 3 | 1 − alpha | 1 − red |
| 4 | Red | Green |
| 5 | 1 − red | 1 − green |
| 6 | Green | Blue |
| 7 | 1 − green | 1 − blue |
| 8 | Blue | |
| 9 | 1 − blue | |

| Mode | Result |
|---|---|
| 0 replace | `a` |
| 1 modulate | `a * b` |
| 2 add | `a + b` |
| 3 add signed | `a + b - 0.5` |
| 4 interpolate | `a * c + b * (1 - c)` |
| 5 subtract | `a - b` |
| 6 add, multiply | `(a + b) * c`, with the sum limited to 1 first |
| 7 multiply, add | `a * b + c` |

In these formulas 1 stands for 255. The 0.5 of add signed is 128. A product is divided by 255 and rounded to the nearest number, and the result is limited to 0–255. Then the scale multiplies it by 1, 2 or 4 (values 0, 1 and 2), and it is limited again.

### The combiner buffer

The buffer keeps an older output for a later stage. It starts as the *black* colour of the material, and works with a delay:

- The first stage reads 0.
- The second stage reads the black colour.
- Every later stage `n` reads the output of stage `n - 2` if stage `n - 1` has its save bit set. If not, it reads the same value as stage `n - 1`.

The save bits for colour and alpha are separate.

### Materials without stages

A material that has no TEV stages uses one of these programs:

| Material | Program |
|---|---|
| No texture | white × corner colour |
| Texture only (flag bit 11) | texture × corner colour |
| Any other | A mix from black to white by the texture, × corner colour |

The last one works for each channel by itself, so red of the texture mixes red of black and white, and so on for alpha. When texture map 0 is L8 or L4, the luminance is used for the alpha too.

## Text

Each glyph is a rectangle with the sheet of the glyph as texture map 0. Its two top corners have the top colour of the text box, and the bottom ones the bottom colour. Glyphs are sampled with the linear filter and clamp.

The material works as usual, so black and white colour the text. Glyph sheets normally have only alpha, which would read as black. For such a sheet, every operand that reads the *colour* of texture map 0 is inverted: the glyph then has the colour 1 everywhere, and the shape is in the alpha.

Glyphs are drawn sheet by sheet, so the order of glyphs on different sheets can differ from the text.

## Windows

The thickness of the frames is the size of their textures. The top left frame gives the left and the top, and the bottom right one the right and the bottom. With one frame, its texture gives all four.

The content fills the area inside the frames, larger on each side by the four growth values. It is drawn first, and then the frames.

**Eight frames**: each corner has the size of its place, and the four sides stretch between them. Every texture covers its piece once.

**One or four frames**: four pieces go round the window, each one from a corner to the start of the next:

| Piece | Covers |
|---|---|
| Top left | The top, up to the right frame |
| Top right | The right side, down to the bottom frame |
| Bottom right | The bottom, back to the left frame |
| Bottom left | The left side, up to the top frame |

Textures keep their size in pixels here. The corner of the picture is at the corner of the window, and the coordinates go on past the other edge, where clamping repeats the last pixel.

With one frame, the picture is of the top left corner. The other pieces flip it: top right horizontally, bottom left vertically, and bottom right both ways. The flip of the frame itself comes after that:

| Flip | `u'` | `v'` |
|---|---|---|
| 0 | `u` | `v` |
| 1 horizontal | `1 - u` | `v` |
| 2 vertical | `u` | `1 - v` |
| 3 by 90° | `v` | `1 - u` |
| 4 by 180° | `1 - u` | `1 - v` |
| 5 by 270° | `1 - v` | `u` |

Frames have white corner colours. With flag bit 1, the four content colours spread over the whole window, and each piece takes the colours at its own corners.

## Alpha test

A material can drop pixels by their alpha after the TEV. The reference is multiplied by 255 and rounded.

| Function | Keeps the pixel when |
|---|---|
| 0 | Never |
| 1 | `alpha < reference` |
| 2 | `alpha <= reference` |
| 3 | `alpha == reference` |
| 4 | `alpha != reference` |
| 5 | `alpha >= reference` |
| 6 | `alpha > reference` |
| 7 | Always |

## Blending

| Equation | Result |
|---|---|
| 0 | The new colour, with no blending |
| 1 | `source * S + target * T` |
| 2 | `source * S - target * T` |
| 3 | `target * T - source * S` |
| 4 | The smaller of both |
| 5 | The larger of both |

`S` and `T` are the source and target factors:

| Value | Factor | Value | Factor |
|---|---|---|---|
| 0 | 0 | 5 | 1 − source alpha |
| 1 | 1 | 6 | Target alpha |
| 2 | Target colour | 7 | 1 − target alpha |
| 3 | 1 − target colour | 8 | Source colour |
| 4 | Source alpha | 9 | 1 − source colour |

The sum is rounded once, at the end, and limited to 0–255. The smaller and larger equations do not use the factors.

A material without a blend mode uses equation 1 with factors 4 and 5. Without a separate blend mode for alpha, the alpha blends like the colour.

The logic operation is not covered here, and lytkit ignores it.

The screen shows the colour of the finished image and ignores its alpha.

## Stereo

For a 3D image, the layout is drawn once for each eye. Each pane moves sideways by its depth, which is the Z of its global matrix:

```text
limit    = 10 mm * 240 / 46.08 mm
parallax = slider * limit / 2 * far / (far - base)
shift    = parallax * (1 - base / |base - Z|)
```

`base` is 120 and `far` is 1000. The slider goes from 0 to 1. The right eye adds the shift to X and the left eye takes it away.

At Z = 0 there is no shift. A pane with a positive Z comes out of the screen, and one with a negative Z goes in. A whole pane moves by one amount, so a rotated pane does not get depth inside itself.
