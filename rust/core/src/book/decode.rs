use chardetng::{EncodingDetector, Iso2022JpDetection, Utf8Detection};
use encoding_rs::{
    BIG5, DecoderResult, EUC_JP, EUC_KR, Encoding, GB18030, GBK, SHIFT_JIS, UTF_8, UTF_16BE,
    UTF_16LE,
};

pub(super) fn decode(bytes: Vec<u8>, forced: Option<&'static Encoding>) -> (String, &'static str) {
    if let Some(enc) = forced {
        return convert(&bytes, enc);
    }
    if bytes.starts_with(&[255, 254, 0, 0]) || bytes.starts_with(&[0, 0, 254, 255]) {
        let little = bytes[0] == 255;
        let units = bytes[4..].as_chunks::<4>().0;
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
        Ok(text) => return (text, UTF_8.name()),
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
    // UTF-8 和 Qt 一样保留损坏位置的替代字符。其余编码只跳过解码器报告的
    // 无效序列，不能直接删除正文中合法的 U+FFFD。
    if enc == UTF_8 {
        return (
            enc.decode_with_bom_removal(bytes).0.into_owned(),
            enc.name(),
        );
    }
    let name = if enc == GB18030 {
        "GB18030"
    } else {
        enc.name()
    };
    let mut decoder = enc.new_decoder_with_bom_removal();
    let mut text = String::with_capacity(bytes.len());
    loop {
        let (status, read) = decoder.decode_to_string_without_replacement(bytes, &mut text, true);
        bytes = &bytes[read..];
        match status {
            DecoderResult::InputEmpty => return (text, name),
            DecoderResult::OutputFull => text.reserve(8),
            DecoderResult::Malformed(..) => continue,
        }
    }
}
