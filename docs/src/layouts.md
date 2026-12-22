# Layouts

The `.bclyt` layout file, with the magic `CLYT`. It starts with [the file header](introduction.md#the-file-header).

The sections come in this order, and all but `lyt1` can be missing:

| Section | Holds |
|---|---|
| `lyt1` | Screen size and origin |
| `txl1` | Texture names |
| `fnl1` | Font names |
| `mat1` | Materials |
| `pan1`, `pic1`, `txt1`, `wnd1`, `bnd1`, `prt1` | Panes |
| `usd1` | User data of the pane before it |
| `pas1`, `pae1` | Start and end of a list of child panes |
| `grp1` | Groups |
| `grs1`, `gre1` | Start and end of a list of child groups |

## `lyt1`: screen

| Offset | Type | Field |
|---|---|---|
| `08` | `u8` | Origin: 0 puts the root at the top left of the screen, 1 at the centre |
| `09` | `u8[3]` | Reserved |
| `0C` | `f32` | Width |
| `10` | `f32` | Height |

## `txl1` and `fnl1`: names

Both sections hold a list of file names. Materials and text boxes refer to a name by its index.

| Offset | Type | Field |
|---|---|---|
| `08` | `u16` | Number of names |
| `0A` | `u16` | Reserved |
| `0C` | `u32[]` | Offset of each name, counted from `0C` |

The strings follow the offsets. Zero bytes fill the section to a multiple of 4.

## `mat1`: materials

| Offset | Type | Field |
|---|---|---|
| `08` | `u16` | Number of materials |
| `0A` | `u16` | Reserved |
| `0C` | `u32[]` | Offset of each material, counted from the start of the section |

A material starts with a fixed part. Offsets here count from the start of the material.

| Offset | Type | Field |
|---|---|---|
| `00` | `name[20]` | Name |
| `14` | `rgba` | Black: the colour where the texture is 0 |
| `18` | `rgba` | White: the colour where the texture is 1 |
| `1C` | `rgba[5]` | TEV constant colours 0 to 4 |
| `30` | `u32` | Flags |

The flags say which parts follow, in this order:

| Flag bits | Part | Size of each |
|---|---|---|
| 0–1 | Number of texture maps | 4 |
| 2–3 | Number of texture transforms | 20 |
| 4–5 | Number of texture coordinate generators | 4 |
| 6–8 | Number of TEV stages | 12 |
| 9 | Alpha test | 8 |
| 10 | Blend mode | 4 |
| 11 | Texture only; adds no data | – |
| 12 | Blend mode for alpha | 4 |

What the values do is in the [Rendering](rendering.md) chapter.

### Texture map

| Offset | Type | Field |
|---|---|---|
| `00` | `u16` | Index in the texture list |
| `02` | `u8` | Bits 0–1: wrap along S. Bits 2–3: filter when the texture is shrunk |
| `03` | `u8` | Bits 0–1: wrap along T. Bits 2–3: filter when the texture is enlarged |

Wrap modes are 0 clamp, 1 repeat and 2 mirror. Filters are 0 nearest and 1 linear.

### Texture transform

| Offset | Type | Field |
|---|---|---|
| `00` | `vec2` | Translation |
| `08` | `f32` | Rotation in degrees |
| `0C` | `vec2` | Scale |

### Texture coordinate generator

| Offset | Type | Field |
|---|---|---|
| `00` | `u8` | Kind, 0 |
| `01` | `u8` | The pane's texture coordinate set to use, 0 to 2 |
| `02` | `u8[2]` | Reserved |

### TEV stage

| Offset | Type | Field |
|---|---|---|
| `00` | `u32` | Colour combiner |
| `04` | `u32` | Alpha combiner |
| `08` | `u32` | Bits 0–3: constant for colour. Bits 4–7: constant for alpha |

Both combiner words have the same bits:

| Bits | Field |
|---|---|
| 0–3, 4–7, 8–11 | Sources of the three inputs |
| 12–15, 16–19, 20–23 | Operands of the three inputs |
| 24–27 | Mode |
| 28–29 | Scale |
| 30 | Save to the combiner buffer |

### Alpha test

| Offset | Type | Field |
|---|---|---|
| `00` | `u8` | Function |
| `01` | `u8[3]` | Reserved |
| `04` | `f32` | Reference, 0 to 1 |

### Blend mode

| Offset | Type | Field |
|---|---|---|
| `00` | `u8` | Equation |
| `01` | `u8` | Source factor |
| `02` | `u8` | Target factor |
| `03` | `u8` | Logic operation |

## Panes

The first pane is the root. The children of a pane are the panes between the `pas1` and `pae1` that follow it. Both sections have no data. A pane without children has neither.

```text
pan1 RootPane
pas1
    pic1 Background
    pan1 Menu
    pas1
        txt1 Title
    pae1
pae1
```

Every pane section starts with the same fields:

| Offset | Type | Field |
|---|---|---|
| `08` | `u8` | Flags: bit 0 visible, bit 1 children take the alpha, bit 2 adjusts to the screen |
| `09` | `u8` | Origin: `x + 3 * y` |
| `0A` | `u8` | Alpha |
| `0B` | `u8` | Scale flags |
| `0C` | `name[24]` | Name |
| `24` | `vec3` | Position, relative to the parent |
| `30` | `vec3` | Rotation about X, Y and Z in degrees |
| `3C` | `vec2` | Scale |
| `44` | `vec2` | Width and height |

The origin is the point of the pane's rectangle that sits at its position. `x` is 0 left, 1 centre, 2 right, and `y` is 0 top, 1 centre, 2 bottom.

| Section | Pane | Extra data from `4C` |
|---|---|---|
| `pan1` | Null: groups and moves its children | None |
| `bnd1` | Bounding: an area for hit tests, not drawn | None |
| `pic1` | Picture: one textured rectangle | See below |
| `txt1` | Text box | See below |
| `wnd1` | Window: a content area and frames | See below |
| `prt1` | Part: a place for another layout | Kept as raw bytes |

Corner colours and texture coordinates are always in top left, top right, bottom left, bottom right order. One texture coordinate set is four `vec2` values. T goes down, so (0, 0) is the top left of the image and (1, 1) the bottom right.

### `pic1`: picture

| Offset | Type | Field |
|---|---|---|
| `4C` | `rgba[4]` | Corner colours |
| `5C` | `u16` | Material index |
| `5E` | `u8` | Number of texture coordinate sets |
| `5F` | `u8` | Reserved |
| `60` | `vec2[4][]` | Texture coordinate sets |

### `txt1`: text box

| Offset | Type | Field |
|---|---|---|
| `4C` | `u16` | Size in bytes of the text buffer at run time |
| `4E` | `u16` | Size in bytes of the stored text |
| `50` | `u16` | Material index |
| `52` | `u16` | Font index |
| `54` | `u8` | Text position: `x + 3 * y`, like the origin |
| `55` | `u8` | Line alignment: 0 as the text position, 1 left, 2 centre, 3 right |
| `56` | `u8` | Flags |
| `57` | `u8` | Reserved |
| `58` | `u32` | Offset of the text from the start of the section |
| `5C` | `rgba` | Colour at the top of each glyph |
| `60` | `rgba` | Colour at the bottom of each glyph |
| `64` | `vec2` | Font width and height |
| `6C` | `f32` | Space between characters |
| `70` | `f32` | Space between lines |

The text is UTF-16. A text that is not empty ends with a zero unit, which counts in the stored size. Zero bytes fill the section to a multiple of 4.

### `wnd1`: window

| Offset | Type | Field |
|---|---|---|
| `4C` | `f32[4]` | How far the content grows left, right, up and down |
| `5C` | `u8` | Number of frames: 0, 1, 4 or 8 |
| `5D` | `u8` | Flags |
| `5E` | `u8[2]` | Reserved |
| `60` | `u32` | Offset of the content from the start of the section |
| `64` | `u32` | Offset of the frame table from the start of the section |

The content has the fields of a picture from `4C` on: corner colours, material index, set count, reserved byte and coordinate sets.

The frame table holds one `u32` offset for each frame, also from the start of the section. A frame has 4 bytes:

| Offset | Type | Field |
|---|---|---|
| `00` | `u16` | Material index |
| `02` | `u8` | Flip: 0 none, 1 horizontal, 2 vertical, 3 to 5 turned by 90, 180 and 270 degrees |
| `03` | `u8` | Reserved |

The frames are in this order: top left, top right, bottom left, bottom right, left, right, top, bottom.

| Flag bits | Meaning |
|---|---|
| 0 | Every frame uses the content's material |
| 1 | Frames take the content's corner colours |
| 2–3 | Window kind. Kind 2 has no content |
| 4 | The content is not drawn |

## `usd1`: user data

Named values for the game to read. The section belongs to the pane just before it.

| Offset | Type | Field |
|---|---|---|
| `08` | `u16` | Number of entries |
| `0A` | `u16` | Reserved |
| `0C` | | Entries of 12 bytes |

| Offset | Type | Entry field |
|---|---|---|
| `00` | `u32` | Offset of the name from the start of the entry |
| `04` | `u32` | Offset of the value from the start of the entry |
| `08` | `u16` | Number of values, or the length of a string without its zero byte |
| `0A` | `u8` | Kind: 0 string, 1 `i32` list, 2 `f32` list |
| `0B` | `u8` | Reserved |

After the entries, each entry in turn has its value and then its name. Numbers start on a multiple of 4.

## `grp1`: groups

A group is a list of pane names. Animations use groups to choose which panes they move.

| Offset | Type | Field |
|---|---|---|
| `08` | `name[16]` | Name |
| `18` | `u16` | Number of panes |
| `1A` | `u16` | Reserved |
| `1C` | `name[16][]` | Pane names |

The first group is the root group. Its children are between `grs1` and `gre1`, as with panes. A pane field here is 8 bytes shorter than the name in the pane itself, so a pane in a group can have at most 16 characters in its name.
