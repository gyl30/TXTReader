// One bit per possible UTF-8 start byte. Skip empty regions entirely, and
// retain the ordinal of the first hit so navigation never scans earlier text.
const WORDS: usize = 8;
const BITS: usize = u64::BITS as usize;
const SPAN: usize = WORDS * BITS;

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

#[derive(Default)]
pub struct Hits {
    blocks: Vec<Block>,
    len: usize,
}

impl Hits {
    pub(super) fn find(text: &str, query: &str) -> Self {
        let mut hits = Self::default();
        for (offset, _) in text.match_indices(query) {
            if hits.blocks.last().is_none_or(|b| offset - b.start >= SPAN) {
                hits.blocks.push(Block {
                    start: offset,
                    first: hits.len,
                    words: [0; WORDS],
                });
            }
            let block = hits.blocks.last_mut().unwrap();
            let local = offset - block.start;
            block.words[local / BITS] |= 1 << (local % BITS);
            hits.len += 1;
        }
        hits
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
