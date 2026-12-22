# Animations

The `.bclan` animation file, with the magic `CLAN`. It starts with [the file header](introduction.md#the-file-header).

| Section | Holds |
|---|---|
| `pat1` | Name, frame range and groups |
| `pah1` | Data that playback does not need. Keep it as raw bytes |
| `pai1` | The curves |

An animation belongs to a layout by name: `Title_In.bclan` is the animation `In` of `Title.bclyt`.

## `pat1`: tag

| Offset | Type | Field |
|---|---|---|
| `08` | `u16` | Order among the layout's animations |
| `0A` | `u16` | Number of groups |
| `0C` | `u32` | Offset of the name from the start of the section |
| `10` | `u32` | Offset of the groups from the start of the section |
| `14` | `i16` | First frame |
| `16` | `i16` | Last frame |
| `18` | `u8` | Flags: bit 0, also move the descendants of the panes in the groups |
| `19` | `u8[3]` | Reserved |

A group is a `name[16]` and 4 reserved bytes.

## `pai1`: curves

| Offset | Type | Field |
|---|---|---|
| `08` | `u16` | Number of frames |
| `0A` | `u8` | Not 0 if the animation loops |
| `0B` | `u8` | Reserved |
| `0C` | `u16` | Number of texture names |
| `0E` | `u16` | Number of entries |
| `10` | `u32` | Offset of the entry table from the start of the section |
| `14` | `u32[]` | Offset of each texture name, counted from `14` |

The entry table holds one `u32` offset for each entry, from the start of the section. The data is a tree: an entry holds tags, a tag holds tracks, and a track holds keys. The offsets inside each level count from the start of that level's own data.

### Entry

One pane or material.

| Offset | Type | Field |
|---|---|---|
| `00` | `name[20]` | Name of the pane or material |
| `14` | `u8` | Number of tags |
| `15` | `u8` | 0 for a pane, 1 for a material |
| `16` | `u8[2]` | Reserved |
| `18` | `u32[]` | Offset of each tag from the start of the entry |

### Tag

One kind of value.

| Offset | Type | Field |
|---|---|---|
| `00` | `u8[4]` | Tag magic |
| `04` | `u8` | Number of tracks |
| `05` | `u8[3]` | Reserved |
| `08` | `u32[]` | Offset of each track from the start of the tag |

### Track

One curve, which drives one value.

| Offset | Type | Field |
|---|---|---|
| `00` | `u8` | Index: the texture map, for `CLTP` and `CLTS` |
| `01` | `u8` | Target: which value the curve drives |
| `02` | `u8` | Curve kind: 0 constant, 1 step, 2 Hermite |
| `03` | `u8` | Reserved |
| `04` | `u16` | Number of keys |
| `06` | `u16` | Reserved |
| `08` | `u32` | Offset of the keys from the start of the track |

A key of a constant or step curve is an `f32` frame, an `i16` value and a reserved `u16`. A key of a Hermite curve is three `f32` values: frame, value and slope.

## Tags and targets

| Tag | Drives | Targets |
|---|---|---|
| `CLPA` | Pane | 0–2 position X, Y, Z. 3–5 rotation X, Y, Z. 6–7 scale X, Y. 8–9 width, height |
| `CLVI` | Pane | 0 visible: 0 hides, anything else shows |
| `CLVC` | Pane | 0–15 corner colours, red to alpha for each corner in turn. 16 pane alpha |
| `CLMC` | Material | 0–3 black, 4–7 white, 8–27 TEV constants 0 to 4, each red to alpha |
| `CLTP` | Material | 0 texture: the value is an index in the texture names of the animation |
| `CLTS` | Material | 0–1 translation S, T. 2 rotation. 3–4 scale S, T |

A text box has two colours. Corners 0 and 1 set the top one, and corners 2 and 3 the bottom one.

Tracks with another target change nothing. So do `CLTP` and `CLTS` tracks for a map that the material does not have.

## Values between keys

A curve holds its first value before its first key, and its last value after its last key. A track with one key always has that value.

**Constant and step** curves hold the value of a key until the next key.

**Hermite** curves are smooth. For a frame between key 0 and key 1, with `t = frame - frame0` and `d = frame1 - frame0`, and `s = t / d`:

```text
value = value0 * (2s³ - 3s² + 1)
      + value1 * (-2s³ + 3s²)
      + slope0 * t * (s² - 2s + 1)
      + slope1 * t * (s² - s)
```

Slopes are the change of the value for one frame.

A frame less than 0.001 from the later key takes the value of that key. Two Hermite keys on the same frame make a jump: up to that frame the curve moves to the first one, and on the frame it has the value of the second.

## Turning values into colours

| Value | Rule |
|---|---|
| `CLVC` colours and alpha | Add 0.5, drop the fraction, and keep the low 8 bits. A negative result gives 0 |
| `CLMC` colours | Add 0.5, clamp to 0–255, and drop the fraction |

The two differ above 255: a `CLVC` value of 256 wraps to 0, and a `CLMC` value of 256 gives 255. A Hermite curve can go past its keys, so this shows up in real animations.

How an animation plays, and which panes it moves, is in the [Runtime behaviour](runtime.md#animations) chapter.
