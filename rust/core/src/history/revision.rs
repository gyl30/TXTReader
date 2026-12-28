use serde::{Deserialize, Serialize};

const COUNT: usize = 12;

#[derive(Clone, Serialize, Deserialize)]
pub(super) struct Samples([u64; COUNT]);

fn fingerprint(bytes: &[u8]) -> u64 {
    u64::from_le_bytes(blake3::hash(bytes).as_bytes()[..8].try_into().unwrap())
}

fn locations(length: usize) -> [std::ops::Range<usize>; COUNT] {
    let stride = length / COUNT;
    let size = stride.min(64);
    std::array::from_fn(|i| {
        let start = i * stride;
        start..start + size
    })
}

impl Samples {
    pub fn capture(text: &str) -> Option<Self> {
        (text.len() >= COUNT * 3)
            .then(|| Self(locations(text.len()).map(|range| fingerprint(&text.as_bytes()[range]))))
    }

    pub fn revision(&self, old_len: usize, text: &str) -> Option<Revision> {
        let bytes = text.as_bytes();
        let delta = bytes.len().checked_signed_diff(old_len)?;
        if old_len < COUNT * 3 || delta.unsigned_abs() > old_len / 4 {
            return None;
        }
        let mut matches = 0;
        let mut before = 0;
        let mut after = old_len;
        for (range, hash) in locations(old_len).into_iter().zip(self.0) {
            let same = |start: usize| {
                bytes
                    .get(start..start + range.len())
                    .is_some_and(|s| fingerprint(s) == hash)
            };
            let prefix = same(range.start);
            let suffix = delta != 0 && range.start.checked_add_signed(delta).is_some_and(same);
            if prefix || suffix {
                matches += 1;
            }
            if prefix && !suffix {
                before = range.end;
            } else if suffix && !prefix {
                after = after.min(range.start);
            }
        }
        (matches >= COUNT * 3 / 4).then_some(Revision {
            before,
            after,
            delta,
        })
    }
}

#[derive(Default)]
pub(super) struct Revision {
    before: usize,
    after: usize,
    delta: isize,
}

impl Revision {
    pub fn map(&self, text: &str, offset: usize) -> usize {
        if self.delta == 0 || offset <= self.before {
            return offset;
        }
        let shifted = offset.saturating_add_signed(self.delta);
        if offset >= self.after {
            return shifted;
        }
        let alignment = |at: usize| {
            if !text.is_char_boundary(at) {
                0
            } else if at == 0 || text.as_bytes()[at - 1] == b'\n' {
                2
            } else {
                1
            }
        };
        match alignment(offset).cmp(&alignment(shifted)) {
            std::cmp::Ordering::Greater => offset,
            std::cmp::Ordering::Less => shifted,
            _ if offset <= self.before.midpoint(self.after) => offset,
            _ => shifted,
        }
    }
}
