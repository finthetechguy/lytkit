# Runtime behaviour

How a loaded layout moves, before anything is drawn. A frame has these steps:

1. Run the buttons with the input of the frame.
2. Update the animations.
3. Work out the matrix and alpha of every pane.
4. [Render](rendering.md).

## Space

Layouts use a space with X to the right, Y up and Z out of the screen. One unit is one pixel. The point (0, 0) is the centre of the screen. The upper screen is 400×240 and the lower one 320×240.

## Matrices

The matrix of a pane turns points in the pane into points on the screen:

```text
global = global of the parent * T * Rz * Ry * Rx * S
```

`S` scales X and Y, `T` moves by the position, and the rotations are counterclockwise for positive angles, seen from the positive end of the axis:

```text
Rx = 1  0  0      Ry =  c  0  s      Rz = c -s  0
     0  c -s            0  1  0           s  c  0
     0  s  c           -s  0  c           0  0  1
```

A point is a column on the right of the matrix. Scaling a pane scales its children, their positions included. The size of a pane changes only its own rectangle.

The root pane starts from the origin of the layout. That is the screen centre, or with origin 0 in `lyt1`, a point half the layout's width to the left of it and half the height above it.

The rectangle of a pane is `width` × `height`, placed so that its origin point is at (0, 0) in the space of the pane.

There is no perspective. Z does not change the size or the order of panes, only the stereo shift.

## Alpha

```text
global alpha = alpha / 255                               without influence
global alpha = alpha / 255 * global alpha of the parent  with influence
```

A pane is influenced only when its *parent* has flag bit 1. The flag does not reach further by itself: if a child does not have the flag, its own children start again from their own alpha.

## Visibility

A hidden pane hides everything below it. A pane with a global alpha of 0 is not drawn, but its children still are.

## Animations

### Which panes move

An animation moves only the panes it is bound to, even if it has curves for others. The binding is one of:

- **Its own group**, when nothing else is asked for: the first group in `pat1` that the layout has. An animation without groups is bound to the whole layout. An animation whose groups are all missing cannot be used.
- **Chosen groups**, named by the game.
- **The whole layout.**

Only the panes that a group lists are bound. Their descendants are bound too when the game asks for it. A bound pane brings its materials, and for a window those of its frames.

Curves find their pane or material by name among the bound ones.

### Play modes

`size` is the number of frames in `pai1`.

| Mode | Starts at | Moves |
|---|---|---|
| Once | 0 | Up to `size - 1`, then ends |
| Once, backwards | `size - 1` | Down to 0, then ends |
| Loop | 0 | Up, and from `size` back to 0 |
| Loop, backwards | 0 | Down, and from 0 back to `size` |
| Back and forth | 0 | Up to `size - 1`, down to 0, and again |

The loop flag in the file picks loop or once when the game does not choose a mode.

A loop reaches frames between `size - 1` and `size`, and wraps by taking away `size`, so it keeps the fraction. Back and forth stops at each end and loses it.

### Update

An update applies the values at the current frame, and then moves the frame on. The first update after a start therefore shows the first frame.

When a one-time animation reaches its last frame, the next update applies that frame, stops the animation and reports that it ended. An animation of 31 frames that moves by 1 ends in its 31st update.

A stopped animation leaves the values that it set. Animations of a layout run in the order they were made, so when two drive the same value, the later one wins.

Moving a stopped animation to another frame shows that frame in the next update, once.

## Text

The font is scaled so that its width and height become the font size of the text box:

```text
sx = font size X / font width
sy = font size Y / font height
line height = line feed * sy + line space
```

A line break is the character `0x0A`. Other characters below `0x20` are skipped.

The width of a line is the sum of `character width * sx` for its characters, plus the character space between each two. The text block is as wide as the widest line. Its height is `(lines - 1) * line height + font height * sy`.

The text position places the block in the pane's rectangle, and the line alignment places each line in the block. Centring uses half of a size rounded up to a whole unit: a block 21 wide starts 11 to the left of the centre. A half that is less than 0.001 above a whole number is not rounded up.

Each glyph is drawn at the pen:

```text
left   = pen + left space * sx
right  = left + glyph width * sx
top    = top of the line - (ascent - baseline) * sy
bottom = top - cell height * sy
pen    = pen + character width * sx + character space
```

A glyph with a glyph width of 0 is not drawn, but moves the pen. A line wider than the pane breaks between characters. A character starts a new line when its advance and the character space before it would pass the pane width, so a line that fits exactly stays whole. Spaces are treated like other characters, and a line always keeps at least one character.

A game can also ask for text to shrink to fit, which turns wrapping off. A block wider than the pane then has `sx` and the character space multiplied by `pane width / block width`. The height stays.

## Attached layouts

A layout can hang on a pane of another layout. Its root pane then behaves like a child of that pane: it takes the matrix, and the alpha if the pane has the influence flag. The root pane of an attached layout always has the influence flag on.

An attached layout is drawn after the children of its pane, updated after the layout that holds it, and hidden with its pane. A layout cannot be attached to itself or to a layout that hangs on it.

## Hit tests

A point is in a pane when the inverse of the pane's matrix puts it in the pane's rectangle, edges included. A pane with a scale of 0 is never hit. A touch at pixel (`x`, `y`) of the lower screen is the point (`x - 160`, `120 - y`).

Small touch moves are smoothed. While the screen is touched, a move of less than 1.5 pixels goes a tenth of the way in each frame, and a longer one is taken at once. The fraction of the result is dropped.

## Buttons

A button is a layout. The first letter of its name gives its kind:

| Letter | Kind | Acts |
|---|---|---|
| `R` | Repeat | Again and again while it is held |
| `T` | Toggle | Once, then stays checked |
| Any other | Normal | Once, then waits until the game resets it |

The area to touch is the bounding panes in the group `Group_00`, or all bounding panes when the layout has no such group. Hidden panes cannot be hit.

A button plays the animations that carry its name. A missing one is skipped.

| Animation | Plays when |
|---|---|
| `_Select` | The button is pressed or gets the focus |
| `_UnSelect` | It is let go. Without this one, `_Select` plays backwards |
| `_Decide` | It is released on the button |
| `_UnDecide` | It is reset or unchecked |
| `_Invalid` | It becomes unavailable. Plays backwards when it is available again |
| `_Repeat` | A repeat button is held long enough to repeat |

### Normal and toggle buttons

1. A touch that *starts* on the button presses it. A touch that slides on from outside does nothing.
2. The pressed button holds the touch, and no other button reacts until it lets go.
3. When the touch slides off, the button is let go but still holds the touch. Sliding back on presses it again.
4. When the touch ends on the button, `_Decide` plays. When that animation is over, the button acts.
5. A normal button stays decided and blocks the other buttons until the game resets it. A toggle becomes checked, and unchecks the other toggles in its radio group as soon as it is released.

A checked toggle does not react to touches.

### Repeat buttons

A repeat button acts after it is held for 20 frames, and then every 5 frames. If it is let go before the first repeat, it acts once at that moment. Sliding off stops the repeat and does not act.

### Focus

The D-pad and the Circle Pad move a focus between buttons, and A decides the button that has it. The first press puts the focus on the button that had it last, or on the first button.

From there, the focus goes to the neighbour that the game set for the direction, or else to the nearest button that way. The distance between two centres is `along + 2 * across`, where `along` is the part in the direction and must be at least 1.

Touching the screen clears the focus. While the screen is touched, or a button holds the input, keys do nothing.
