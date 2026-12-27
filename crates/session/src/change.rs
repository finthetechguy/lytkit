//! A change to one or more files that is applied as a whole.

use std::sync::Arc;

use lytkit_format::{Animation, Layout};

use crate::history::{Content, Files};
use crate::{Error, Session};

/// The files that one edit changes. See [`Session::change`].
#[derive(Debug)]
pub struct Change<'a> {
    pub(crate) session: &'a Session,
    pub(crate) files: Files,
}

impl Change<'_> {
    /// A layout, with the changes made so far.
    pub fn layout(&self, path: &str) -> Result<Arc<Layout>, Error> {
        match self.files.get(path) {
            Some(Content::Layout(layout)) => Ok(layout.clone()),
            Some(content) => read(path, content, Layout::read).map(Arc::new),
            None => self.session.layout(path),
        }
    }

    /// An animation, with the changes made so far.
    pub fn animation(&self, path: &str) -> Result<Arc<Animation>, Error> {
        match self.files.get(path) {
            Some(Content::Animation(animation)) => Ok(animation.clone()),
            Some(content) => read(path, content, Animation::read).map(Arc::new),
            None => self.session.animation(path),
        }
    }

    /// A layout to change.
    pub fn layout_mut(&mut self, path: &str) -> Result<&mut Layout, Error> {
        let layout = self.layout(path)?;
        self.files.insert(path.into(), Content::Layout(layout));
        match self.files.get_mut(path) {
            Some(Content::Layout(layout)) => Ok(Arc::make_mut(layout)),
            _ => Err(Error::NoFile(path.into())),
        }
    }

    /// An animation to change.
    pub fn animation_mut(&mut self, path: &str) -> Result<&mut Animation, Error> {
        let animation = self.animation(path)?;
        self.files
            .insert(path.into(), Content::Animation(animation));
        match self.files.get_mut(path) {
            Some(Content::Animation(animation)) => Ok(Arc::make_mut(animation)),
            _ => Err(Error::NoFile(path.into())),
        }
    }

    /// The bytes of a file, with the changes made so far.
    pub fn bytes(&self, path: &str) -> Result<Arc<[u8]>, Error> {
        match self.files.get(path) {
            Some(content) => encode(path, content),
            None => self.session.bytes(path),
        }
    }

    /// Replaces the bytes of a file that is in the archive.
    pub fn set_bytes(&mut self, path: &str, data: Vec<u8>) -> Result<(), Error> {
        self.session.bytes(path)?;
        self.files.insert(path.into(), Content::Bytes(data.into()));
        Ok(())
    }
}

pub(crate) fn encode(path: &str, content: &Content) -> Result<Arc<[u8]>, Error> {
    content.encode().map_err(|error| Error::File {
        path: path.into(),
        error,
    })
}

fn read<T>(
    path: &str,
    content: &Content,
    parse: impl FnOnce(&[u8]) -> lytkit_format::Result<T>,
) -> Result<T, Error> {
    parse(&encode(path, content)?).map_err(|error| Error::File {
        path: path.into(),
        error,
    })
}
