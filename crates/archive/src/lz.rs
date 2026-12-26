//! The token loops that LZ10 and LZ11 share.

use alloc::vec::Vec;

use crate::{Error, ErrorKind, Result};

/// Longest distance a back reference can reach.
const WINDOW: usize = 0x1000;

/// Shortest run worth a back reference.
const MIN_RUN: usize = 3;

/// How many earlier places the encoder tries for each match.
const MAX_CHAIN: usize = 256;

/// A match this long is taken without looking for a longer one at the next byte.
const LAZY_LIMIT: usize = 0x20;

const HASH_BITS: u32 = 15;

pub(crate) fn eof(src: &[u8], pos: usize, needed: usize) -> Error {
    Error::new(
        ErrorKind::UnexpectedEof {
            needed,
            available: src.len().saturating_sub(pos),
        },
        pos,
    )
}

// Fails when `size` is over the limit, or more than the input can produce.
pub(crate) fn check_size(size: usize, limit: usize, possible: usize) -> Result<()> {
    let max = if size > limit { limit } else { possible };
    if size > max {
        return Err(Error::new(ErrorKind::TooLarge { count: size, max }, 1));
    }
    Ok(())
}

// Reads groups from `pos` until `size` bytes are out; `token` reads one back reference.
pub(crate) fn inflate(
    src: &[u8],
    mut pos: usize,
    size: usize,
    flag_mask: u8,
    token: impl Fn(&[u8], &mut usize) -> Result<(usize, usize)>,
) -> Result<Vec<u8>> {
    let mut out = Vec::with_capacity(size);
    while out.len() < size {
        let flags = *src.get(pos).ok_or_else(|| eof(src, pos, 1))? ^ flag_mask;
        pos += 1;
        for bit in (0..8).rev() {
            if out.len() >= size {
                break;
            }
            if flags >> bit & 1 == 0 {
                out.push(*src.get(pos).ok_or_else(|| eof(src, pos, 1))?);
                pos += 1;
                continue;
            }
            let start = pos;
            let (len, disp) = token(src, &mut pos)?;
            let Some(from) = out.len().checked_sub(disp) else {
                return Err(Error::invalid(
                    "back reference before the start of the output",
                    start,
                ));
            };
            // Copies byte by byte, since a run may overlap the bytes it is writing.
            for i in 0..len.min(size - out.len()) {
                out.push(out[from + i]);
            }
        }
    }
    Ok(out)
}

// Appends the groups for `src` to `out`; `push` writes one back reference.
pub(crate) fn deflate(
    src: &[u8],
    out: &mut Vec<u8>,
    max_run: usize,
    min_dist: usize,
    flag_mask: u8,
    mut push: impl FnMut(&mut Vec<u8>, usize, usize, usize),
) {
    let mut finder = MatchFinder::new(src, max_run, min_dist);
    let mut flags_at = 0;
    let mut tokens = 8;
    let mut pos = 0;
    while pos < src.len() {
        if tokens == 8 {
            flags_at = out.len();
            out.push(0);
            tokens = 0;
        }
        let (mut len, dist) = finder.longest(pos);
        if (MIN_RUN..LAZY_LIMIT).contains(&len) && pos + 1 < src.len() {
            finder.insert(pos);
            let (next, _) = finder.longest(pos + 1);
            if next > len + 1 {
                len = 0;
            }
            finder.skip_to(pos + 1);
        }
        if len >= MIN_RUN {
            out[flags_at] |= !flag_mask & (0x80 >> tokens);
            push(out, len, dist, pos);
            finder.insert_range(pos, pos + len);
            pos += len;
        } else {
            out[flags_at] |= flag_mask & (0x80 >> tokens);
            out.push(src[pos]);
            finder.insert_range(pos, pos + 1);
            pos += 1;
        }
        tokens += 1;
    }
}

// Finds earlier runs through chains of places that share a 3-byte hash.
struct MatchFinder<'a> {
    src: &'a [u8],
    max_run: usize,
    min_dist: usize,
    head: Vec<u32>,
    prev: Vec<u32>,
    // Every place before this one is in the chains.
    inserted: usize,
}

const NONE: u32 = u32::MAX;

impl<'a> MatchFinder<'a> {
    fn new(src: &'a [u8], max_run: usize, min_dist: usize) -> Self {
        MatchFinder {
            src,
            max_run,
            min_dist,
            head: alloc::vec![NONE; 1 << HASH_BITS],
            prev: alloc::vec![NONE; src.len()],
            inserted: 0,
        }
    }

    fn hash(&self, pos: usize) -> usize {
        let v = u32::from(self.src[pos]) << 16
            | u32::from(self.src[pos + 1]) << 8
            | u32::from(self.src[pos + 2]);
        (v.wrapping_mul(0x9e37_79b1) >> (32 - HASH_BITS)) as usize
    }

    fn insert(&mut self, pos: usize) {
        if pos < self.inserted {
            return;
        }
        if pos + MIN_RUN <= self.src.len() {
            let h = self.hash(pos);
            self.prev[pos] = self.head[h];
            self.head[h] = pos as u32;
        }
        self.inserted = pos + 1;
    }

    fn insert_range(&mut self, from: usize, to: usize) {
        for pos in from.max(self.inserted)..to {
            self.insert(pos);
        }
    }

    fn skip_to(&mut self, pos: usize) {
        self.insert_range(self.inserted, pos);
    }

    // The longest earlier run that matches the bytes at `pos`, as (length, distance).
    fn longest(&self, pos: usize) -> (usize, usize) {
        let src = self.src;
        if pos + MIN_RUN > src.len() {
            return (0, 0);
        }
        let limit = (src.len() - pos).min(self.max_run);
        let lowest = pos.saturating_sub(WINDOW);
        let (mut best, mut best_dist) = (0, 0);
        let mut cand = self.head[self.hash(pos)];
        // The chain head may be too close, or `pos` itself after the lazy check.
        while cand != NONE && cand as usize + self.min_dist > pos {
            cand = self.prev[cand as usize];
        }
        let mut tries = MAX_CHAIN;
        while cand != NONE && cand as usize >= lowest && tries > 0 {
            let c = cand as usize;
            if src[c + best] == src[pos + best] {
                let len = src[c..c + limit]
                    .iter()
                    .zip(&src[pos..pos + limit])
                    .take_while(|(a, b)| a == b)
                    .count();
                if len > best {
                    best = len;
                    best_dist = pos - c;
                    if len == limit {
                        break;
                    }
                }
            }
            cand = self.prev[c];
            tries -= 1;
        }
        (best, best_dist)
    }
}
