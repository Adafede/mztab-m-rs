//! Push-based streaming TSV reader ([`StreamReader`]).

use alloc::vec::Vec;

use super::event::Event;
use super::typer::{Typer, strip_ending};
use crate::model::layout::LineEnding;

/// A push-based reader: feed it chunks of bytes, get events for every
/// complete line.
///
/// It owns only a buffer for the line that straddles two chunks, so memory
/// stays proportional to the longest line. Events borrow from the chunk (or
/// that buffer) and live only for the callback; call `into_owned` on an
/// event to keep it.
///
/// Chunk boundaries never change the events: feeding a document in any
/// split produces the same events as [`parse_bytes`](crate::parse_bytes) sees.
///
/// # Examples
///
/// ```
/// use mztab_m::{Event, StreamReader};
///
/// let mut reader = StreamReader::new();
/// let mut rows = 0;
/// let mut count = |event: Event<'_>| rows += usize::from(matches!(event, Event::Smf(..)));
/// reader.push(b"MTD\tmzTab-version\t2.1.0-M\nSFH\tSMF_ID\nSMF\t1\nSM", &mut count);
/// reader.push(b"F\t2", &mut count);
/// reader.finish(&mut count);
/// assert_eq!(rows, 2);
/// ```
#[derive(Debug, Default)]
pub struct StreamReader {
    typer: Typer,
    pending: Vec<u8>,
}

const MAX_PENDING_CAPACITY: usize = 65_536;

impl StreamReader {
    /// A reader at the start of a document.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Reads `chunk`, calling `on` for the events of every line it completes.
    pub fn push(&mut self, chunk: &[u8], on: &mut dyn FnMut(Event<'_>)) {
        for piece in chunk.split_inclusive(|&b| b == b'\n') {
            if !piece.ends_with(b"\n") {
                // The chunk ends inside a line.
                self.pending.extend_from_slice(piece);
            } else if self.pending.is_empty() {
                let (text, ending) = strip_ending(piece, true);
                self.typer.line(text, ending, on);
            } else {
                self.pending.extend_from_slice(piece);
                let mut line = core::mem::take(&mut self.pending);
                let (text, ending) = strip_ending(&line, true);
                self.typer.line(text, ending, on);
                line.clear();
                if line.capacity() > MAX_PENDING_CAPACITY {
                    line.shrink_to(MAX_PENDING_CAPACITY);
                }
                self.pending = line;
            }
        }
    }

    /// Ends the document, reading a last line that has no line break.
    pub fn finish(mut self, on: &mut dyn FnMut(Event<'_>)) {
        if !self.pending.is_empty() {
            let line = core::mem::take(&mut self.pending);
            self.typer.line(&line, LineEnding::None, on);
        }
    }
}

#[cfg(test)]
mod tests {
    #[cfg(target_arch = "wasm32")]
    use wasm_bindgen_test::wasm_bindgen_test as test;

    use alloc::vec::Vec;

    use super::{Event, MAX_PENDING_CAPACITY, StreamReader};

    #[test]
    fn oversized_straddling_line_shrinks_pending_capacity() {
        let mut events = 0_usize;
        let mut on = |_: Event<'_>| events += 1;

        let mut reader = StreamReader::new();
        let mut prefix = b"MTD\ttitle\t".to_vec();
        prefix.resize(MAX_PENDING_CAPACITY + 1024, b'a');
        reader.push(&prefix, &mut on);
        let grown = reader.pending.capacity();
        assert!(grown > MAX_PENDING_CAPACITY);

        reader.push(b"\n", &mut on);
        assert_eq!(reader.pending.capacity(), MAX_PENDING_CAPACITY);

        // Exactly at the limit leaves capacity untouched; below keeps smaller capacity.
        let mut small = StreamReader::new();
        small.push(&[b'x'; 32], &mut on);
        small.push(b"\n", &mut on);
        assert!(small.pending.capacity() < MAX_PENDING_CAPACITY);

        let mut at_limit = StreamReader::new();
        let mut exact = Vec::with_capacity(MAX_PENDING_CAPACITY);
        exact.resize(MAX_PENDING_CAPACITY - 1, b'y');
        at_limit.pending = exact;
        at_limit.push(b"\n", &mut on);
        assert_eq!(at_limit.pending.capacity(), MAX_PENDING_CAPACITY);
        assert_eq!(events, 5);
    }
}
