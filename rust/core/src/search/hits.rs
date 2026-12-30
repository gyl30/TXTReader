// One bit per possible UTF-8 start byte. Skip empty regions entirely, and
// retain the ordinal of the first hit so navigation never scans earlier text.
const WORDS: usize = 8;
const BITS: usize = u64::BITS as usize;
const SPAN: usize = WORDS * BITS;

#[derive(Clone)]
struct Block {
    start: usize,
    first: usize,
    words: [u64; WORDS],
}

impl Block {
    fn offsets(&self) -> impl Iterator<Item = usize> + '_ {
        self.words
            .iter()
            .enumerate()
            .flat_map(move |(word, &bits)| {
                let mut remaining = bits;
                std::iter::from_fn(move || {
                    if remaining == 0 {
                        return None;
                    }
                    let bit = remaining.trailing_zeros() as usize;
                    remaining &= remaining - 1;
                    Some(self.start + word * BITS + bit)
                })
            })
    }
}

#[derive(Clone, Default)]
pub struct Hits {
    blocks: Vec<Block>,
    len: usize,
}

impl Hits {
    pub(super) fn find(
        text: &str,
        query: &str,
        mut keep_searching: impl FnMut(&Self, usize) -> bool,
    ) -> Option<Self> {
        const CHUNK: usize = 64 * 1024;
        const DENSE_BYTES_PER_HIT: usize = 16;
        let mut hits = Self::default();
        if !keep_searching(&hits, text.len()) {
            return None;
        }
        if query.is_empty() || query.len() > text.len() {
            return Some(hits);
        }
        let mut start = 0;
        let finder = memchr::memmem::Finder::new(query);
        let mut dense = false;
        while start + query.len() <= text.len() {
            let end = text.ceil_char_boundary(start + query.len() + CHUNK.max(query.len()));
            let mut last_end = start;
            let before = hits.len;
            let mut record = |offset: usize| {
                let offset = start + offset;
                hits.push(offset);
                last_end = offset + query.len();
            };
            let chunk = &text[start..end];
            if dense {
                chunk
                    .match_indices(query)
                    .for_each(|(offset, _)| record(offset));
            } else {
                finder.find_iter(chunk.as_bytes()).for_each(record);
            }
            if !keep_searching(&hits, text.len() - end) {
                return None;
            }
            dense = hits.len - before > chunk.len() / DENSE_BYTES_PER_HIT;
            let first_unchecked = text.ceil_char_boundary(end - query.len() + 1);
            start = last_end.max(first_unchecked);
        }
        Some(hits)
    }

    fn push(&mut self, offset: usize) {
        if self.blocks.last().is_none_or(|b| offset - b.start >= SPAN) {
            self.blocks.push(Block {
                start: offset,
                first: self.len,
                words: [0; WORDS],
            });
        }
        let block = self.blocks.last_mut().unwrap();
        let local = offset - block.start;
        block.words[local / BITS] |= 1 << (local % BITS);
        self.len += 1;
    }

    pub fn len(&self) -> usize {
        self.len
    }

    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    pub fn get(&self, index: usize) -> Option<usize> {
        if index >= self.len {
            return None;
        }
        let end = self.blocks.partition_point(|b| b.first <= index);
        let block = &self.blocks[end - 1];
        block.offsets().nth(index - block.first)
    }

    pub(super) fn iter_from(&self, offset: usize) -> impl Iterator<Item = (usize, usize)> + '_ {
        let first = self.blocks.partition_point(|b| b.start + SPAN <= offset);
        self.blocks[first..]
            .iter()
            .flat_map(|block| (block.first..).zip(block.offsets()))
            .skip_while(move |&(_, start)| start < offset)
    }
}
