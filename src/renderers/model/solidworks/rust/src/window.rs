//! The unpacked data of a stream, a stretch at a time. The display data of a
//! large assembly is several times the size of its file, and would not fit
//! into the memory of the engine as a whole.

use std::borrow::Cow;

use crate::bytes;
use crate::container::{frame, unpack_frame, Packed, MOST_PACKED};
use crate::inflate::{Inflate, ROOM};

/// How much more is unpacked at least.
const STEP: usize = 8 << 20;
/// What stays before the place that is read: readers look back a little, and
/// deflate data repeats what is up to 32 KB before.
const BEHIND: usize = 1 << 16;
/// Readers look so far ahead without telling; see [`bytes::needed`].
const AHEAD: usize = 1 << 20;

pub struct Window<'a> {
    data: Cow<'a, [u8]>,
    source: Source<'a>,
    /// Bytes from the start of `data` to the end of the stream.
    left: usize,
    is_damaged: bool,
}

enum Source<'a> {
    /// All that is left is in the window.
    Done,
    Frames { packed: Cow<'a, [u8]>, at: usize },
    Deflate(Box<Inflate<'a>>),
}

impl<'a> Window<'a> {
    pub fn new(packed: Packed<'a>) -> Self {
        let (source, left) = match packed {
            Packed::Not(data) => return Self::whole(data),
            Packed::Frames(packed) => {
                let mut sizes = 0usize;
                let mut at = 0;
                while let Some((size, _, next)) = frame(&packed, at) {
                    sizes = sizes.saturating_add(size);
                    at = next;
                }
                (Source::Frames { packed, at: 0 }, sizes)
            }
            // The size cannot be true.
            Packed::Deflate(packed, size) if size > packed.len().saturating_mul(MOST_PACKED) => {
                return Self { is_damaged: true, ..Self::whole(Cow::default()) };
            }
            Packed::Deflate(packed, size) => (Source::Deflate(Box::new(Inflate::new(packed))), size),
        };
        Self { data: Cow::default(), source, left, is_damaged: false }
    }

    /// Data that is there already.
    pub fn whole(data: Cow<'a, [u8]>) -> Self {
        Self { left: data.len(), data, source: Source::Done, is_damaged: false }
    }

    pub fn data(&self) -> &[u8] {
        &self.data
    }

    /// Up to where the data can be read as if all of the stream was there.
    pub fn end(&self) -> usize {
        if self.is_whole() { self.data.len() } else { self.data.len().saturating_sub(AHEAD) }
    }

    /// Whether the data is all that is left of the stream.
    pub fn is_whole(&self) -> bool {
        matches!(self.source, Source::Done)
    }

    /// The data cannot be unpacked to its end.
    pub fn is_damaged(&self) -> bool {
        self.is_damaged
    }

    /// Whether what was read since [`bytes::start`] could be different with more
    /// of the stream.
    pub fn is_short(&self) -> bool {
        let needed = bytes::needed();
        !self.is_whole() && needed > self.data.len() && needed <= self.left
    }

    /// Goes on in the stream. What is before `at` is let go but for a little,
    /// and `at` is changed to be the same place as before. Gives how many bytes went.
    pub fn go_on(&mut self, at: &mut usize) -> usize {
        // With as much as was asked for, reading goes on right away.
        let wanted = if self.is_short() { bytes::needed() + AHEAD } else { 0 };
        let gone = at.saturating_sub(BEHIND);
        let data = self.data.to_mut();
        data.drain(..gone);
        *at -= gone;
        self.left -= gone;
        let size = (data.len() + STEP).max(wanted.saturating_sub(gone));
        let is_unpacked = match &mut self.source {
            Source::Done => Some(true),
            Source::Frames { packed, at } => frames(packed, at, data, size),
            Source::Deflate(inflate) => deflate(inflate, data, size, self.left),
        };
        if is_unpacked != Some(false) {
            self.source = Source::Done;
            self.is_damaged |= is_unpacked.is_none();
        }
        gone
    }
}

/// Unpacks until there are `size` bytes, and tells whether that was all.
/// `None` when it cannot be unpacked.
fn frames(packed: &[u8], at: &mut usize, data: &mut Vec<u8>, size: usize) -> Option<bool> {
    while data.len() < size {
        let Some((size, frame, next)) = frame(packed, *at) else { return Some(true) };
        data.extend_from_slice(&unpack_frame(frame, size)?);
        *at = next;
    }
    Some(false)
}

/// The same for deflate data, which must not give more than `most` bytes.
fn deflate(inflate: &mut Inflate, data: &mut Vec<u8>, size: usize, most: usize) -> Option<bool> {
    let start = data.len();
    // With one byte more than there can be, the end is seen when all is there.
    let size = size.min(most.saturating_add(1));
    data.resize(size + ROOM, 0);
    let end = inflate.go_on(data, start, size)?;
    data.truncate(end);
    (end <= most).then_some(inflate.is_done())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::stored;

    /// Reads a stream to its end and gives what was in it.
    fn all(mut window: Window) -> Option<Vec<u8>> {
        let (mut at, mut bytes) = (0, Vec::new());
        while !window.is_whole() {
            bytes.extend_from_slice(&window.data()[at..]);
            at = window.data().len();
            window.go_on(&mut at);
            assert!(window.data().len() <= 2 * STEP + BEHIND);
        }
        bytes.extend_from_slice(&window.data()[at..]);
        (!window.is_damaged()).then_some(bytes)
    }

    #[test]
    fn gives_all_of_a_stream_in_stretches() {
        let data: Vec<u8> = (0..3 * STEP as u32 / 2).flat_map(|i| (i / 3).to_le_bytes()).collect();
        let packed = miniz_oxide::deflate::compress_to_vec(&data, 1);
        assert!(all(Window::new(Packed::Deflate(&packed, data.len()))).as_ref() == Some(&data));
        // The size is not right, or the data ends too soon.
        assert!(all(Window::new(Packed::Deflate(&packed, data.len() - 1))).is_none());
        assert!(all(Window::new(Packed::Deflate(&packed[..packed.len() / 2], data.len()))).is_none());
        let frames: Vec<u8> = data
            .chunks(1 << 20)
            .flat_map(|part| {
                let zlib = [&[0x78, 1], &*stored(part), &[0; 4]].concat();
                [&(part.len() as u32).to_le_bytes()[..], &(zlib.len() as u32).to_le_bytes(), &zlib].concat()
            })
            .collect();
        assert!(all(Window::new(Packed::Frames(frames.into()))).as_ref() == Some(&data));
    }

    #[test]
    fn knows_when_more_could_change_what_was_read() {
        let data = vec![7; 4 * STEP];
        let packed = miniz_oxide::deflate::compress_to_vec(&data, 1);
        let mut window = Window::new(Packed::Deflate(&packed, data.len()));
        let mut at = 0;
        window.go_on(&mut at);
        let end = window.data().len();
        bytes::start();
        assert!(!window.is_short() && window.end() < end);
        let read = |window: &Window, length| {
            bytes::start();
            assert!(bytes::Reader::new(window.data(), 50).take(length).is_none());
            window.is_short()
        };
        // The stream has so many bytes, or never had them.
        assert!(read(&window, end) && !read(&window, data.len()));
        bytes::start();
        assert_eq!(bytes::find(window.data(), &[8], 9, usize::MAX), None);
        assert!(window.is_short());
        at = end;
        assert_eq!(window.go_on(&mut at), end - BEHIND);
        assert_eq!((at, window.data()[at]), (BEHIND, 7));
    }
}
