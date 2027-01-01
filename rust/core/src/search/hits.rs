const WORDS: usize = 16;
const BITS: usize = u64::BITS as usize;
const SPAN: usize = WORDS * BITS;
const DENSE_BYTES_PER_HIT: usize = u16::BITS as usize;
const CAPACITY: usize = SPAN / DENSE_BYTES_PER_HIT;

// 相对位置和位图使用等长的数组。沿用搜索器对上一段命中密度的判断。
#[derive(Clone)]
enum Positions {
    Sparse { values: [u16; CAPACITY], len: u8 },
    Dense([u64; WORDS]),
}

#[derive(Clone)]
struct Block {
    start: usize,
    first: usize,
    positions: Positions,
}

impl Block {
    fn push(&mut self, offset: usize) -> bool {
        let local = offset - self.start;
        match &mut self.positions {
            Positions::Sparse { values, len }
                if (*len as usize) < CAPACITY && local <= u16::MAX as usize =>
            {
                values[*len as usize] = local as u16;
                *len += 1;
            }
            Positions::Dense(words) if local < SPAN => {
                words[local / BITS] |= 1 << (local % BITS);
            }
            _ => return false,
        }
        true
    }

    fn offsets(&self) -> impl Iterator<Item = usize> + '_ {
        let (sparse, dense): (&[u16], &[u64]) = match &self.positions {
            Positions::Sparse { values, len } => (&values[..*len as usize], &[]),
            Positions::Dense(words) => (&[], words),
        };
        sparse
            .iter()
            .map(|&n| self.start + n as usize)
            .chain(dense.iter().enumerate().flat_map(move |(word, &bits)| {
                bits_set(bits).map(move |bit| self.start + word * BITS + bit)
            }))
    }
}

fn bits_set(mut bits: u64) -> impl Iterator<Item = usize> {
    std::iter::from_fn(move || {
        if bits == 0 {
            return None;
        }
        let bit = bits.trailing_zeros() as usize;
        bits &= bits - 1;
        Some(bit)
    })
}

// 单个 UTF-8 字符的命中不会重叠。固定窗口宽度后，热循环只需比较字节。
fn scan_char<const N: usize>(text: &[u8], needle: [u8; N], mut record: impl FnMut(usize)) {
    for (offset, bytes) in text.array_windows::<N>().enumerate() {
        if *bytes == needle {
            record(offset);
        }
    }
}

fn scan_dense(chunk: &str, query: &str, mut record: impl FnMut(usize)) {
    let bytes = chunk.as_bytes();
    let single = query.chars().nth(1).is_none();
    match query.as_bytes() {
        [a] => scan_char(bytes, [*a], record),
        [a, b] if single => scan_char(bytes, [*a, *b], record),
        [a, b, c] if single => scan_char(bytes, [*a, *b, *c], record),
        [a, b, c, d] if single => scan_char(bytes, [*a, *b, *c, *d], record),
        _ => chunk
            .match_indices(query)
            .for_each(|(offset, _)| record(offset)),
    }
}

fn byte_mask(bytes: &[u8], target: u8) -> u64 {
    const LOW: u64 = 0x7f7f_7f7f_7f7f_7f7f;
    let mut bits = 0;
    for (i, group) in bytes[..BITS].as_chunks::<8>().0.iter().enumerate() {
        let diff = u64::from_le_bytes(*group) ^ u64::from_ne_bytes([target; 8]);
        // 每个零字节留下一个高位。先屏蔽高位，避免加法向邻字节进位。
        let flags = !(((diff & LOW) + LOW) | diff | LOW);
        let packed = (flags >> 7).wrapping_mul(0x0102_0408_1020_4080) >> 56;
        bits |= packed << (8 * i);
    }
    bits
}

fn non_overlapping_pairs(candidates: u64) -> u64 {
    // 与 Qt 版相同，利用进位让每段连续候选从自身首位开始隔位取一。
    const EVEN: u64 = 0x5555_5555_5555_5555;
    let starts = candidates & !(candidates << 1);
    candidates & (candidates.wrapping_add(starts & EVEN) ^ EVEN)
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
            let before = hits.len;
            let chunk = &text[start..end];
            let consumed = if dense && query.len() <= 2 {
                hits.scan_short_blocks(start, chunk.as_bytes(), query.as_bytes())
            } else {
                0
            };
            let mut last_end = start + consumed;
            let record = |offset: usize| {
                let offset = start + consumed + offset;
                hits.push(offset, dense);
                last_end = offset + query.len();
            };
            if dense && consumed == 0 {
                scan_dense(chunk, query, record);
            } else {
                finder
                    .find_iter(&chunk.as_bytes()[consumed..])
                    .for_each(record);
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

    fn scan_short_blocks(&mut self, start: usize, text: &[u8], query: &[u8]) -> usize {
        let mut offset = 0;
        let mut occupied = 0;
        while text.len() - offset >= SPAN + query.len() - 1 {
            let first = self.len;
            let mut words = [0; WORDS];
            for word in &mut words {
                let heads = byte_mask(&text[offset..], query[0]);
                *word = match query {
                    [a, b] if a == b => {
                        let next = u64::from(text[offset + BITS] == *a);
                        let candidates = heads & ((heads >> 1) | (next << 63));
                        let pairs = non_overlapping_pairs(candidates & !occupied);
                        occupied = pairs >> 63;
                        pairs
                    }
                    [_, b] => heads & byte_mask(&text[offset + 1..], *b),
                    _ => heads,
                };
                self.len += word.count_ones() as usize;
                offset += BITS;
            }
            if self.len > first {
                self.blocks.push(Block {
                    start: start + offset - SPAN,
                    first,
                    positions: Positions::Dense(words),
                });
            }
        }
        offset + occupied as usize
    }

    fn push(&mut self, offset: usize, dense: bool) {
        let row = self.len;
        self.len += 1;
        if let Some(block) = self.blocks.last_mut()
            && block.push(offset)
        {
            return;
        }
        let positions = if dense {
            let mut words = [0; WORDS];
            words[0] = 1;
            Positions::Dense(words)
        } else {
            Positions::Sparse {
                values: [0; CAPACITY],
                len: 1,
            }
        };
        self.blocks.push(Block {
            start: offset,
            first: row,
            positions,
        });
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
        let rank = index - block.first;
        match &block.positions {
            Positions::Sparse { values, .. } => Some(block.start + values[rank] as usize),
            Positions::Dense(words) => {
                let mut remaining = rank;
                for (word, &bits) in words.iter().enumerate() {
                    let count = bits.count_ones() as usize;
                    if remaining < count {
                        return bits_set(bits)
                            .nth(remaining)
                            .map(|bit| block.start + word * BITS + bit);
                    }
                    remaining -= count;
                }
                None
            }
        }
    }

    pub(super) fn iter_from(&self, offset: usize) -> impl Iterator<Item = (usize, usize)> + '_ {
        let first = self
            .blocks
            .partition_point(|b| b.start <= offset)
            .saturating_sub(1);
        self.blocks[first..]
            .iter()
            .flat_map(|block| (block.first..).zip(block.offsets()))
            .skip_while(move |&(_, start)| start < offset)
    }
}
