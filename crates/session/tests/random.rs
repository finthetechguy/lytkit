//! Random edits, compared with a record of every state.

use lytkit_format::{Layout, layout::PaneKind};
use lytkit_session::{NewPane, Session};
use lytkit_testkit::fixtures;

struct Random(u64);

impl Random {
    fn below(&mut self, n: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 16) as usize % n
    }
}

fn random_edit(session: &mut Session, path: &str, r: &mut Random) {
    let layout = session.layout(path).unwrap();
    let names: Vec<String> = layout.panes().map(|p| p.pane.name.to_string()).collect();
    let name = names[r.below(names.len())].clone();
    let other = names[r.below(names.len())].clone();
    let groups = layout.group_names();
    let group = groups[r.below(groups.len())].clone();
    let (what, n) = (r.below(15), r.below(200));
    // Edits that the layout does not allow must leave no trace, so errors are fine here.
    let kinds = [
        NewPane::Null,
        NewPane::Picture,
        NewPane::Text,
        NewPane::Bounding,
    ];
    let _ = match what {
        9 => session.add_pane(path, &name, kinds[n % 4]).map(drop),
        10 => session.duplicate_pane(path, &name).map(drop),
        11 => session.delete_pane(path, &name),
        12 => session.rename_pane(path, &name, &format!("P_New_{n}"), &[]),
        13 => session.move_pane(path, &name, &other, Some(n % 3)),
        14 => session.remove_from_group(path, &group, &name),
        _ => Ok(()),
    };
    if what >= 9 {
        return;
    }
    let _ = session.edit(path, "Random edit", |layout: &mut Layout| {
        let pane = &mut layout.pane_mut(&name).unwrap().pane;
        match what {
            0 => pane.translate.y += n as f32,
            1 => pane.alpha = n as u8,
            2 => pane.scale.x = n as f32 / 50.0,
            3 => {
                if let PaneKind::Text(text) = pane.kind.content_mut() {
                    text.set_text(&"x".repeat(n))?;
                }
            }
            4 => drop(layout.remove_pane(&name)?),
            5 => layout.reparent_pane(&name, &other, None)?,
            6 => layout.reorder_pane(&name, n % 4)?,
            7 => layout.add_group_member(&group, &name)?,
            _ => drop(layout.add_texture(&format!("texture_{n}.bclim"))?),
        }
        Ok(())
    });
}

fn run(archive: &str, path: &str, seed: u64) {
    let files = fixtures::all();
    let data = &files.iter().find(|(n, _)| n == archive).unwrap().1;
    let mut session = Session::open(data).unwrap();
    let mut r = Random(seed);
    // The archive after each step that can be undone, and the number of steps done.
    let mut states = vec![data.clone()];
    let mut at = 0;
    for _ in 0..60 {
        match r.below(6) {
            0 => at -= usize::from(session.undo().is_some()),
            1 => at += usize::from(session.redo().is_some()),
            _ => {
                let before = session.state();
                random_edit(&mut session, path, &mut r);
                if session.state() != before {
                    at += 1;
                    states.truncate(at);
                    states.push(session.write().unwrap());
                }
            }
        }
        let written = session.write().unwrap();
        assert!(written == states[at], "seed {seed}");
        let back = Session::open(&written).unwrap();
        assert_eq!(back.layout(path).unwrap(), session.layout(path).unwrap());
    }
    while session.undo().is_some() {
        at -= 1;
        assert!(session.write().unwrap() == states[at], "seed {seed}");
    }
    assert_eq!(at, 0);
    while session.redo().is_some() {
        at += 1;
        assert!(session.write().unwrap() == states[at], "seed {seed}");
    }
    assert_eq!(at + 1, states.len());
}

#[test]
fn random_edits_undo_to_the_original() {
    for seed in 1..=20 {
        run("archive.arc", "blyt/layout.bclyt", seed);
    }
}

#[test]
fn random_cafe_edits_undo_to_the_original() {
    for seed in 1..=20 {
        run("archive.sarc", "blyt/layout_2.bflyt", seed);
        run("archive.sarc", "blyt/layout_5.bflyt", seed);
    }
}
