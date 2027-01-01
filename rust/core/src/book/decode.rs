use std::{
    io::{Read, Seek},
    sync::Arc,
};

use chardetng::{EncodingDetector, Iso2022JpDetection, Utf8Detection};
use encoding_rs::{
    BIG5, DecoderResult, EUC_JP, EUC_KR, Encoding, GB18030, GBK, ISO_2022_JP, SHIFT_JIS, UTF_8,
    UTF_16BE, UTF_16LE,
};

use super::{BookError, MAX_BYTES};

const BLOCK: usize = 256 * 1024;

pub(super) fn read(
    file: impl Read + Seek,
    size: usize,
    forced: Option<&'static Encoding>,
    mut previous: Option<Arc<String>>,
) -> Result<(Arc<String>, &'static str), BookError> {
    let mut input = file.take(MAX_BYTES + 1);
    let mut matched = 0;
    let stream = size >= BLOCK && forced.is_none_or(|enc| enc == UTF_8);
    let capacity = if stream && previous.is_some() {
        BLOCK
    } else {
        size
    };
    let mut text = String::with_capacity(capacity);
    let mut block = Vec::new();
    let mut normalized = false;
    if stream {
        block.reserve_exact(BLOCK + 5);
        loop {
            let n = input.by_ref().take(BLOCK as u64).read_to_end(&mut block)?;
            if input.limit() == 0 {
                return Err(BookError::TooLarge);
            }
            if matched == 0 && text.is_empty() {
                if block.starts_with(b"\xef\xbb\xbf") {
                    block.drain(..3);
                    normalized = true;
                } else if forced.is_none()
                    && (block.is_ascii()
                        || block.contains(&0)
                        || Encoding::for_bom(&block).is_some())
                {
                    break;
                }
            }
            // 整块读满时，把最后一个字符留到下一块，避免切断 UTF-8 序列。
            let end = if n < BLOCK {
                block.len()
            } else {
                let tail = block.len() - 4;
                let end = block[tail..]
                    .iter()
                    .rposition(|b| b & 0xc0 != 0x80)
                    .map_or(block.len(), |i| tail + i);
                // CR 和随后的 LF 必须交给同一块处理。
                end - usize::from(block[end - 1] == b'\r')
            };
            let Ok(part) = simdutf8::basic::from_utf8(&block[..end]) else {
                break;
            };
            if memchr::memchr2(0, b'\r', part.as_bytes()).is_none() {
                text.push_str(part);
            } else if part.contains('\0') {
                break;
            } else {
                append_lines(&mut text, part);
                normalized = true;
            }
            // 只复用逐块核对过的正文。遇到编辑或截断时，补回已验证的前缀。
            if let Some(old) = &previous {
                let rest = &old[matched..];
                if n < BLOCK && text == rest {
                    return Ok((old.clone(), UTF_8.name()));
                }
                if n == BLOCK && rest.starts_with(&text) {
                    matched += text.len();
                    text.clear();
                } else {
                    text.reserve_exact(size.saturating_sub(text.len()));
                    text.insert_str(0, &old[..matched]);
                    previous = None;
                }
            }
            if n < BLOCK {
                return Ok((Arc::new(text), UTF_8.name()));
            }
            block.drain(..end);
        }
    }
    let mut bytes = text.into_bytes();
    if normalized || matched > 0 {
        // 回退解码时需要原始签名和换行。
        input.get_mut().rewind()?;
        input.set_limit(MAX_BYTES + 1);
        bytes.clear();
    } else {
        bytes.extend_from_slice(&block);
    }
    bytes.reserve_exact(size.saturating_sub(bytes.len()));
    input.read_to_end(&mut bytes)?;
    if bytes.len() as u64 > MAX_BYTES {
        return Err(BookError::TooLarge);
    }
    let (mut text, encoding) = decode(bytes, forced);
    if text.contains('\0') {
        return Err(BookError::Binary);
    }
    if text.contains('\r') {
        let mut normalized = String::with_capacity(text.len());
        append_lines(&mut normalized, &text);
        text = normalized;
    }
    Ok((Arc::new(text), encoding))
}

fn append_lines(out: &mut String, part: &str) {
    let mut start = 0;
    for end in memchr::memchr_iter(b'\r', part.as_bytes()) {
        out.push_str(&part[start..end]);
        out.push('\n');
        start = end + 1 + usize::from(part.as_bytes().get(end + 1) == Some(&b'\n'));
    }
    out.push_str(&part[start..]);
}

fn decode(bytes: Vec<u8>, forced: Option<&'static Encoding>) -> (String, &'static str) {
    if let Some(enc) = forced {
        return convert(&bytes, enc);
    }
    if bytes.starts_with(&[255, 254, 0, 0]) || bytes.starts_with(&[0, 0, 254, 255]) {
        let little = bytes[0] == 255;
        let units = bytes.as_chunks::<4>().0;
        let text = units
            .iter()
            .filter_map(|&unit| {
                char::from_u32(if little {
                    u32::from_le_bytes(unit)
                } else {
                    u32::from_be_bytes(unit)
                })
            })
            .collect();
        return (text, if little { "UTF-32LE" } else { "UTF-32BE" });
    }
    if let Some(enc) = Encoding::for_bom(&bytes)
        .map(|(enc, _)| enc)
        .or_else(|| utf16(&bytes))
    {
        return convert(&bytes, enc);
    }
    let bytes = match String::from_utf8(bytes) {
        Ok(text) => {
            if text.is_ascii()
                && let Some(decoded) = seven_bit(&text)
            {
                return decoded;
            }
            return (text, UTF_8.name());
        }
        Err(error) => error.into_bytes(),
    };
    let start = bytes.iter().position(|b| !b.is_ascii()).unwrap_or_default();
    let end = (start + 1024 * 1024).min(bytes.len());
    // 尽量在完整行末取样，不让末尾截断的多字节字符排除整本书的编码。
    let sample = &bytes[start..end];
    let sample = sample
        .iter()
        .rposition(|&b| b == b'\n')
        .filter(|&pos| pos >= sample.len() / 2)
        .map_or(sample, |pos| &sample[..=pos]);
    let mut detector = EncodingDetector::new(Iso2022JpDetection::Allow);
    detector.feed(sample, false);
    let guess = detector.guess(None, Utf8Detection::Allow);
    let enc = if guess == GBK {
        GB18030
    } else if guess == BIG5 || (sample.len() > 4 && [EUC_JP, EUC_KR, SHIFT_JIS].contains(&guess)) {
        guess
    } else {
        short_chinese(&bytes[start..]).unwrap_or(guess)
    };
    convert(&bytes, enc)
}

// These encodings switch between ASCII and double-byte text without setting bit 7.
fn seven_bit(text: &str) -> Option<(String, &'static str)> {
    let korean = text.contains("\x1b$)C");
    if !korean && text.contains('\x1b') {
        let decoded =
            ISO_2022_JP.decode_without_bom_handling_and_without_replacement(text.as_bytes())?;
        return (!decoded.is_ascii()).then(|| (decoded.into_owned(), ISO_2022_JP.name()));
    }
    if !korean && !text.contains("~{") {
        return None;
    }

    // HZ and ISO-2022-KR use GB 2312 and KS X 1001 pairs respectively.
    let mut bytes = text.as_bytes();
    let mut output = Vec::with_capacity(bytes.len());
    let mut shifted = false;
    let mut has_pair = false;
    while let Some((&first, rest)) = bytes.split_first() {
        bytes = rest;
        match (korean, shifted, first) {
            (true, false, 0x1b) => bytes = rest.strip_prefix(b"$)C")?,
            (true, false, 0x0e) => shifted = true,
            (true, true, 0x0f) => shifted = false,
            (true, _, 0x0e | 0x0f) => return None,
            (false, _, b'~') => {
                let (&escape, tail) = rest.split_first()?;
                bytes = tail;
                match escape {
                    b'{' if !shifted => shifted = true,
                    b'}' if shifted => shifted = false,
                    b'~' if !shifted => output.push(b'~'),
                    b'\n' => {}
                    b'\r' => bytes = tail.strip_prefix(b"\n")?,
                    _ => return None,
                }
            }
            (_, true, b'!'..=b'~') if korean || first <= b'w' => {
                let (&second @ b'!'..=b'~', tail) = rest.split_first()? else {
                    return None;
                };
                output.extend([first | 0x80, second | 0x80]);
                has_pair = true;
                bytes = tail;
            }
            (_, true, _) => return None,
            (_, false, _) => output.push(first),
        }
    }
    if shifted || !has_pair {
        return None;
    }
    let (codec, name) = if korean {
        (EUC_KR, "ISO-2022-KR")
    } else {
        (GBK, "HZ-GB-2312")
    };
    let decoded = codec.decode_without_bom_handling_and_without_replacement(&output)?;
    Some((decoded.into_owned(), name))
}

// “一”等汉字也会在另一侧带零，不能仅凭单个空字节决定字节序。
fn utf16(bytes: &[u8]) -> Option<&'static Encoding> {
    if !bytes.len().is_multiple_of(2) {
        return None;
    }
    let pairs = bytes[..bytes.len().min(8192)].as_chunks::<2>().0;
    let mut count = [0; 2];
    let mut space = [false; 2];
    let mut han = [0; 2];
    for pair in pairs {
        if *pair == [0, 0] {
            return None;
        }
        for side in 0..2 {
            let ch = pair[side];
            if (0x4e..=0x9f).contains(&pair[1 - side]) {
                han[side] += 1;
            }
            if pair[1 - side] == 0 && (ch.is_ascii_whitespace() || (b' '..=b'~').contains(&ch)) {
                count[side] += 1;
                space[side] |= ch.is_ascii_whitespace();
            }
        }
    }
    for side in 0..2 {
        if count[side] >= 2
            && count[side] >= 2 * count[1 - side]
            && (space[side] || count[side] == pairs.len())
        {
            return Some(if side == 0 { UTF_16LE } else { UTF_16BE });
        }
    }
    // 短中文标题可能只有一个空格或换行，另一侧的零字节也可能一样多。
    // 已经是有效 UTF-8 的含零文本不能凭这个弱信号放行。
    for side in 0..2 {
        if space[side] && !space[1 - side] && han[side] >= 2 && str::from_utf8(bytes).is_err() {
            return Some(if side == 0 { UTF_16LE } else { UTF_16BE });
        }
    }
    None
}

// 统计检测器对很短的汉字串容易误判。仅在双字节全部落入常用字区或标点区时消歧，
// 两种编码都成立时优先 GB2312 一级汉字，其他内容仍交给统计检测器。
fn short_chinese(mut bytes: &[u8]) -> Option<&'static Encoding> {
    if bytes.len() > 64 {
        return None;
    }
    let (mut gb, mut big5, mut pairs) = (0, 0, 0);
    while let Some((&lead, rest)) = bytes.split_first() {
        bytes = rest;
        if lead.is_ascii() {
            continue;
        }
        let (&trail, rest) = bytes.split_first()?;
        bytes = rest;
        let high = (0xa1..=0xfe).contains(&trail);
        if matches!(lead, 0xa1 | 0xa3) && high {
            continue;
        }
        pairs += 1;
        if (0xb0..=0xd7).contains(&lead) && high {
            gb += 1;
        }
        if (0xa4..=0xc6).contains(&lead) && (high || (0x40..=0x7e).contains(&trail)) {
            big5 += 1;
        }
    }
    match pairs {
        0..=1 => None,
        n if n == gb => Some(GB18030),
        n if n == big5 => Some(BIG5),
        _ => None,
    }
}

fn convert(mut bytes: &[u8], enc: &'static Encoding) -> (String, &'static str) {
    let name = if enc == GB18030 {
        "GB18030"
    } else {
        enc.name()
    };
    // Qt 的 fromUtf8 先消费签名，其他编码由 iconv 原样转出开头的 U+FEFF。
    let mut decoder = if enc == UTF_8 {
        enc.new_decoder_with_bom_removal()
    } else {
        enc.new_decoder_without_bom_handling()
    };
    let mut text = String::with_capacity(bytes.len());
    loop {
        let (status, read) = decoder.decode_to_string_without_replacement(bytes, &mut text, true);
        bytes = &bytes[read..];
        match status {
            DecoderResult::InputEmpty => return (text, name),
            DecoderResult::OutputFull => text.reserve(8),
            DecoderResult::Malformed(len, _) if enc == UTF_8 => {
                text.extend(std::iter::repeat_n(
                    char::REPLACEMENT_CHARACTER,
                    usize::from(len),
                ));
            }
            DecoderResult::Malformed(..) => continue,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    fn read(
        file: impl Read + Seek,
        size: usize,
        forced: Option<&'static Encoding>,
    ) -> Result<(String, &'static str), BookError> {
        super::read(file, size, forced, None).map(|(text, name)| (Arc::unwrap_or_clone(text), name))
    }

    #[test]
    fn read_keeps_multibyte_characters_across_blocks_and_at_eof() {
        for ch in ['é', '章', '🌊'] {
            for split in 1..=ch.len_utf8() {
                let mut text = "正文".to_owned();
                text.push_str(&"x".repeat(BLOCK - split - text.len()));
                text.push(ch);
                for suffix in ["", "下一行\n"] {
                    let input = format!("{text}{suffix}");
                    let (actual, name) =
                        read(Cursor::new(input.as_bytes()), input.len(), None).unwrap();
                    assert_eq!(name, "UTF-8");
                    assert_eq!(actual, input);
                }
            }
        }
    }

    #[test]
    fn signed_utf8_preserves_interior_markers_and_recovers_late_errors() {
        let body = "第七章 夜航\r\n渡口的灯还亮着。\n".repeat(BLOCK / 20);
        let input = format!("\u{feff}{body}\u{feff}尾声");
        let expected = format!("{}\u{feff}尾声", body.replace("\r\n", "\n"));
        for forced in [None, Some(UTF_8)] {
            let (text, name) = read(Cursor::new(input.as_bytes()), input.len(), forced).unwrap();
            assert_eq!(name, "UTF-8");
            assert_eq!(text, expected);
            let mut damaged = input.as_bytes().to_vec();
            damaged.extend_from_slice(b"\xff\xff");
            let (text, _) = read(Cursor::new(&damaged), damaged.len(), forced).unwrap();
            assert_eq!(text, format!("{expected}��"));
        }
    }

    #[test]
    fn rereading_a_shared_prefix_matches_a_fresh_decode() {
        let prefix = "山路尽头，江面上还有一盏灯。🌙\n".repeat(BLOCK / 16);
        let previous = Arc::new(format!("{prefix}尾声"));
        let mut damaged = previous.as_bytes().to_vec();
        damaged.extend_from_slice(b"\xff\xfe");
        for input in [
            previous.as_bytes().to_vec(),
            format!("\u{feff}{}", previous.replace('\n', "\r\n")).into_bytes(),
            format!("{prefix}番外").into_bytes(),
            format!("{previous}\n续章").into_bytes(),
            prefix.into_bytes(),
            damaged,
        ] {
            for forced in [None, Some(UTF_8)] {
                let (expected, name) = read(Cursor::new(&input), input.len(), forced).unwrap();
                let (text, encoding) = super::read(
                    Cursor::new(&input),
                    input.len(),
                    forced,
                    Some(previous.clone()),
                )
                .unwrap();
                assert_eq!(encoding, name);
                assert!(text.as_str() == expected);
            }
        }
    }

    #[test]
    fn normalizes_line_endings_at_block_boundaries() {
        for split in 0..=5 {
            let mut prefix = "正文".to_owned();
            prefix.push_str(&"a".repeat(BLOCK - prefix.len() - split));
            let input = format!("{prefix}\r\n\r🌊\r\r\n尾\r");
            let (text, _) = read(Cursor::new(&input), input.len(), None).unwrap();
            assert_eq!(text, format!("{prefix}\n\n🌊\n\n尾\n"));
        }
    }

    #[test]
    fn late_invalid_bytes_after_crlf_use_original_input() {
        let mut bytes = "正文\r\n".repeat(BLOCK / 6).into_bytes();
        bytes.extend_from_slice(&[0xc4, 0xe3, 0xba, 0xc3]);
        let actual = read(Cursor::new(&bytes), bytes.len(), None).unwrap();
        let (text, encoding) = decode(bytes, None);
        assert_eq!(actual, (text.replace("\r\n", "\n"), encoding));
    }

    #[test]
    fn invalid_late_bytes_preserve_the_whole_input_for_detection() {
        let mut bytes = "汉".repeat(BLOCK / 3 + 1).into_bytes();
        bytes.extend_from_slice(&[0xc4, 0xe3, 0xba, 0xc3]);
        bytes.extend_from_slice(&vec![b'a'; BLOCK]);
        let result = read(Cursor::new(bytes.as_slice()), bytes.len(), None).unwrap();
        assert_eq!(result, decode(bytes, None));
    }

    #[test]
    fn large_inputs_still_respect_encoding_hints() {
        let ascii = "hello ~{test~}\n".repeat(BLOCK / 10);
        let (text, name) = read(Cursor::new(ascii.as_bytes()), ascii.len(), None).unwrap();
        assert_eq!(name, "HZ-GB-2312");
        assert!(text.starts_with("hello 翦篝\n"));
        let (text, _) = read(Cursor::new(ascii.as_bytes()), ascii.len(), Some(UTF_8)).unwrap();
        assert_eq!(text, ascii);
        let signed = format!("\u{feff}{ascii}");
        let (text, name) = read(Cursor::new(signed.as_bytes()), signed.len(), None).unwrap();
        assert_eq!(name, "UTF-8");
        assert_eq!(text, ascii);
    }
}
