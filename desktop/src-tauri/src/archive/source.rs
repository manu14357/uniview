//! The file that an archive is, as the libraries read it.

use std::fs::File;
use std::io::{self, ErrorKind, Read, Seek, SeekFrom};
use std::path::Path;
use std::sync::Arc;

use super::STEP;
use crate::item::Progress;

/// An archive on the disk, read in large pieces. A copy opens the file itself, so that each thread has its own place in it.
/// Reading fails when the work is to end: some libraries read a lot before they ask anybody.
pub struct Source<'a> {
    path: Arc<Path>,
    file: Option<File>,
    size: u64,
    at: u64,
    /// A piece of the file, and where it starts.
    buffer: Vec<u8>,
    start: u64,
    step: usize,
    progress: &'a dyn Progress,
}

impl<'a> Source<'a> {
    pub fn open(path: &Path, progress: &'a dyn Progress) -> io::Result<Self> {
        let file = File::open(path)?;
        let size = file.metadata()?.len();
        Ok(Self { path: path.into(), file: Some(file), size, at: 0, buffer: Vec::new(), start: 0, step: STEP, progress })
    }

    /// For an archive of which only a little is read here and there.
    pub fn in_steps_of(self, step: usize) -> Self {
        Self { step, ..self }
    }
}

impl Clone for Source<'_> {
    fn clone(&self) -> Self {
        Self { path: self.path.clone(), file: None, buffer: Vec::new(), at: 0, start: 0, ..*self }
    }
}

impl Read for Source<'_> {
    fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
        let skip = self.at.checked_sub(self.start).and_then(|skip| usize::try_from(skip).ok());
        let skip = match skip.filter(|skip| *skip < self.buffer.len()) {
            Some(skip) => skip,
            None => {
                if self.at >= self.size || out.is_empty() {
                    return Ok(0);
                }
                if !self.progress.goes_on() {
                    return Err(io::Error::other("the work was ended"));
                }
                if self.file.is_none() {
                    self.file = Some(File::open(&self.path)?);
                }
                let Some(file) = &mut self.file else { return Ok(0) };
                file.seek(SeekFrom::Start(self.at))?;
                // Nothing is left in it if reading fails.
                let mut buffer = std::mem::take(&mut self.buffer);
                buffer.resize(self.step, 0);
                let count = file.read(&mut buffer)?;
                buffer.truncate(count);
                self.buffer = buffer;
                self.start = self.at;
                0
            }
        };
        let count = out.len().min(self.buffer.len() - skip);
        out[..count].copy_from_slice(&self.buffer[skip..skip + count]);
        self.at += count as u64;
        Ok(count)
    }
}

impl Seek for Source<'_> {
    fn seek(&mut self, to: SeekFrom) -> io::Result<u64> {
        let at = match to {
            SeekFrom::Start(at) => Some(at),
            SeekFrom::Current(by) => self.at.checked_add_signed(by),
            SeekFrom::End(by) => self.size.checked_add_signed(by),
        };
        self.at = at.ok_or(ErrorKind::InvalidInput)?;
        Ok(self.at)
    }
}
