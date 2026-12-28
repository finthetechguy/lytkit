//! Undo steps.

use std::collections::BTreeMap;
use std::sync::Arc;

use lytkit_format::{Animation, Layout};

/// The contents of a changed file.
#[derive(Debug, Clone)]
pub(crate) enum Content {
    Bytes(Arc<[u8]>),
    Layout(Arc<Layout>),
    Animation(Arc<Animation>),
}

impl Content {
    pub(crate) fn encode(&self) -> lytkit_format::Result<Arc<[u8]>> {
        Ok(match self {
            Content::Bytes(data) => data.clone(),
            Content::Layout(layout) => layout.write()?.into(),
            Content::Animation(animation) => animation.write()?.into(),
        })
    }
}

/// Changed files by path. A file that is not listed has the contents from the archive.
pub(crate) type Files = BTreeMap<String, Content>;

/// The files of one step, before and after it. `None` is the file from the archive.
#[derive(Debug, Clone)]
pub(crate) struct Step {
    pub(crate) label: String,
    pub(crate) files: BTreeMap<String, (Option<Content>, Option<Content>)>,
    /// The state number after the step.
    pub(crate) state: u64,
}

#[derive(Debug, Default)]
pub(crate) struct History {
    done: Vec<Step>,
    undone: Vec<Step>,
    /// The highest state number given out.
    last: u64,
    saved: u64,
    /// The number of steps before the open gesture.
    gesture: Option<usize>,
}

impl History {
    /// A number that names the current contents, which is 0 for the archive as it was opened.
    pub(crate) fn state(&self) -> u64 {
        self.done.last().map_or(0, |s| s.state)
    }

    pub(crate) fn is_saved(&self) -> bool {
        self.state() == self.saved
    }

    pub(crate) fn mark_saved(&mut self, state: u64) {
        if state <= self.last {
            self.saved = state;
        }
    }

    pub(crate) fn push(&mut self, label: String, files: Vec<(String, Option<Content>, Content)>) {
        self.undone.clear();
        self.last += 1;
        // A saved state must stay a step of its own, so that undo can return to it.
        let merge = self.gesture.is_some_and(|at| self.done.len() > at) && !self.is_saved();
        if !merge {
            self.done.push(Step {
                label,
                files: BTreeMap::new(),
                state: 0,
            });
        }
        let step = self.done.last_mut().expect("a step was pushed");
        step.state = self.last;
        for (path, before, after) in files {
            step.files.entry(path).or_insert((before, None)).1 = Some(after);
        }
    }

    pub(crate) fn begin_gesture(&mut self) {
        self.gesture.get_or_insert(self.done.len());
    }

    pub(crate) fn end_gesture(&mut self) -> Option<usize> {
        self.gesture.take()
    }

    pub(crate) fn steps(&self) -> usize {
        self.done.len()
    }

    /// Takes back the last step and returns it.
    pub(crate) fn undo(&mut self) -> Option<&Step> {
        self.gesture = None;
        self.undone.push(self.done.pop()?);
        self.undone.last()
    }

    /// Does the last undone step again and returns it.
    pub(crate) fn redo(&mut self) -> Option<&Step> {
        self.gesture = None;
        self.done.push(self.undone.pop()?);
        self.done.last()
    }

    /// Forgets the undone steps.
    pub(crate) fn clear_undone(&mut self) {
        self.undone.clear();
    }

    pub(crate) fn undo_label(&self) -> Option<&str> {
        self.done.last().map(|s| s.label.as_str())
    }

    pub(crate) fn redo_label(&self) -> Option<&str> {
        self.undone.last().map(|s| s.label.as_str())
    }
}
