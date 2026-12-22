# darc archives

An archive with a header, a table of entries, a list of names, and then the file data.

## Header

| Offset | Type | Field |
|---|---|---|
| `00` | `u8[4]` | Magic, `darc` |
| `04` | `u16` | Byte order mark |
| `06` | `u16` | Header size, `0x1C` |
| `08` | `u32` | Version, `0x01000000` |
| `0C` | `u32` | File size |
| `10` | `u32` | Offset of the table, `0x1C` |
| `14` | `u32` | Size of the table with the names |
| `18` | `u32` | Offset of the file data |

## Entries

The table holds 12-byte entries, one for each folder and file.

| Offset | Type | Folder | File |
|---|---|---|---|
| `00` | `u32` | `0x01000000` + name offset | Name offset |
| `04` | `u32` | Index of the parent folder | Offset of the data in the archive |
| `08` | `u32` | Index just past the last entry inside it | Size of the data |

Entry 0 is the root folder. Its last field is the number of entries, which is how a reader finds the end of the table.

Entries are in depth-first order: a folder comes just before everything inside it. An entry with index `i` is inside every folder whose own index is below `i` and whose end index is above `i`.

The names start right after the table. Each is UTF-16 with a zero unit at the end. A name offset is in bytes from the start of the names.

The root normally has an empty name, and often holds one folder called `.`, which holds the rest. A path leaves out both of them: `blyt/Title.bclyt` names a file whether or not the `.` folder is there.

## File data

Files do not have to be stored in table order. Each file starts on a multiple of its alignment, counted from the start of the archive, and zero bytes fill the gaps. An empty file takes no space, and its offset is where the next file would go.

The alignment is not stored, and it differs between archives. Files with the same extension share one, so a reader can take the largest power of two, up to `0x1000`, that divides all of their offsets.

A new file has no source alignment and gets one from its name:

| File | Alignment |
|---|---|
| `*.bclim` | `0x80` |
| Everything else | `0x20` |

The data offset in the header is normally the offset of the first stored file. Some archives give the first multiple of `0x20` after the names instead, even when the first file starts later. A writer keeps such an offset only while the first file with data still starts after it.

A writer that keeps the entry order, the name order, the data order, the alignments and the data offset of the source makes the same bytes again.
