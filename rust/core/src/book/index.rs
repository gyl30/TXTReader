use super::{BookError, Chapter, MAX_CHAPTERS, rule::Rule};
use regex::Regex;
use std::sync::LazyLock;

const NUMBER: &str = "[0-9０-９零〇一二两三四五六七八九十百千万]+";
static HEADING: LazyLock<Regex> = LazyLock::new(|| {
    let prefix = r"(?:.{0,30}?[ \t　卷部集篇】》\])）:：·.、])?";
    Regex::new(&format!(
        r"^(?:{prefix}第({NUMBER})章|[ \t　]*第{NUMBER}回(?:[ \t　:：]|$))"
    ))
    .expect("内置章节规则有效")
});

static SPECIAL: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^(?:序章|楔子|引子|尾声|终章|后记|番外篇?[0-9０-９一二三四五六七八九十]{0,3})(?:[ \t　:：].{0,30})?$")
        .expect("内置特殊标题规则有效")
});

static CHAPTER_NO: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(&format!(r"第({NUMBER})章")).expect("内置章节编号规则有效"));

static GLUED: LazyLock<Regex> = LazyLock::new(|| {
    let suffix = r"(?:[^。，、；？！…”’》）](?:.{0,28}[^。，、；])?)?";
    Regex::new(&format!(r"第({NUMBER})章{suffix}$")).expect("内置连写规则有效")
});

struct Heading<'a> {
    offset: usize,
    title: &'a str,
    number: Option<u64>,
}

pub fn chapters(text: &str, rule: &str) -> Result<Vec<Chapter>, BookError> {
    collect_chapters(text, Rule::Input(rule))
}

pub(super) fn collect_chapters(text: &str, rule: Rule<'_>) -> Result<Vec<Chapter>, BookError> {
    let mut headings = if rule.text().is_empty() {
        automatic_headings(text)?
    } else {
        custom_headings(text, rule)?
    };
    let mut chapters = Vec::with_capacity(headings.len() + 1);
    match headings.first_mut() {
        Some(first) if text[..first.offset].trim().is_empty() => first.offset = 0,
        first => chapters.push(Chapter {
            offset: 0,
            title: if first.is_some() {
                "[前言]"
            } else {
                "[全文]"
            }
            .into(),
            has_heading: false,
        }),
    }
    for (i, h) in headings.iter().enumerate() {
        let end = headings.get(i + 1).map_or(text.len(), |next| next.offset);
        // Qt uses the first visible paragraph, which may extend beyond a custom regex match.
        let first = text[h.offset..end]
            .trim_start()
            .lines()
            .next()
            .unwrap_or_default()
            .trim_end();
        chapters.push(Chapter {
            offset: h.offset,
            title: h.title.to_owned(),
            has_heading: !first.is_empty() && first.encode_utf16().nth(60).is_none(),
        });
    }
    Ok(chapters)
}

// Qt 的近邻去重距离按 UTF-16 单元计，但存入索引的始终是 UTF-8 字节偏移。
fn repeats_previous(
    text: &str,
    previous: Option<&Heading<'_>>,
    offset: usize,
    title: &str,
) -> bool {
    let Some(previous) = previous else {
        return false;
    };
    if text[previous.offset..offset]
        .encode_utf16()
        .nth(49)
        .is_some()
    {
        return false;
    }
    match (CHAPTER_NO.find(previous.title), CHAPTER_NO.find(title)) {
        (Some(a), Some(b)) => a.as_str() == b.as_str(),
        (None, None) => previous
            .title
            .split_whitespace()
            .eq(title.split_whitespace()),
        _ => false,
    }
}

fn custom_headings<'a>(text: &'a str, rule: Rule<'_>) -> Result<Vec<Heading<'a>>, BookError> {
    let mut headings = Vec::new();
    let mut matches = 0;
    super::rule::for_each_match(text, rule, |offset, matched| {
        let title = matched.trim();
        if !title.is_empty() {
            matches += 1;
            if matches > MAX_CHAPTERS {
                return Err(BookError::TooManyChapters);
            }
            if !repeats_previous(text, headings.last(), offset, title) {
                headings.push(Heading {
                    offset,
                    title,
                    number: None,
                });
            }
        }
        Ok(())
    })?;
    Ok(headings)
}

fn special_heading(line: &str) -> bool {
    let title = line.trim_start_matches([' ', '\t', '　']);
    title.starts_with(['序', '楔', '引', '尾', '终', '后', '番']) && SPECIAL.is_match(title)
}

fn automatic_headings(text: &str) -> Result<Vec<Heading<'_>>, BookError> {
    let mut headings = Vec::new();
    let mut glued = Vec::new();
    let mut offset = 0;
    for end in memchr::memchr_iter(b'\n', text.as_bytes()).chain([text.len()]) {
        if offset >= end {
            offset = end + 1;
            continue;
        }
        let body = &text[offset..end];
        let numbered = body.contains('第') && (body.contains('章') || body.contains('回'));
        if (numbered && HEADING.is_match(body)) || special_heading(body) {
            let title = body.trim();
            if !repeats_previous(text, headings.last(), offset, title) {
                let number = CHAPTER_NO.captures(title).and_then(|c| parse_number(&c[1]));
                headings.push(Heading {
                    offset,
                    title,
                    number,
                });
            }
        } else if numbered
            && let Some(caps) = GLUED.captures(body)
            && let Some(number) = parse_number(&caps[1])
        {
            let m = caps.get(0).expect("已匹配连写标题");
            glued.push(Heading {
                offset: offset + m.start(),
                title: m.as_str().trim(),
                number: Some(number),
            });
        }
        offset = end + 1;
        if headings.len() + glued.len() > MAX_CHAPTERS {
            return Err(BookError::TooManyChapters);
        }
    }
    merge_short(text, &mut headings);
    fill_gaps(&mut headings, glued);
    Ok(headings)
}

fn parse_number(s: &str) -> Option<u64> {
    const LIMIT: u64 = 100_000_000;
    let (mut total, mut section, mut n) = (0u64, 0u64, 0u64);
    for ch in s.chars() {
        match ch {
            '万' => {
                total = (total + section + n).saturating_mul(10000);
                section = 0;
                n = 0;
            }
            '十' | '百' | '千' => {
                let unit = match ch {
                    '十' => 10,
                    '百' => 100,
                    _ => 1000,
                };
                section = section.checked_add(n.max(1).checked_mul(unit)?)?;
                n = 0;
            }
            _ => {
                let digit = match ch {
                    '０'..='９' => ch as u32 - '０' as u32,
                    '〇' => 0,
                    '两' => 2,
                    '0'..='9' => ch.to_digit(10)?,
                    _ => "零一二三四五六七八九".chars().position(|c| c == ch)? as u32,
                };
                n = n * 10 + u64::from(digit);
            }
        }
        if total > LIMIT || n > LIMIT {
            return Some(LIMIT);
        }
    }
    Some(total + section + n)
}

fn numbered_sequence(headings: &[Heading<'_>]) -> Vec<bool> {
    let mut tails = Vec::<(u64, usize)>::new();
    let mut previous = vec![None; headings.len()];
    for (i, heading) in headings.iter().enumerate() {
        let Some(number) = heading.number else {
            continue;
        };
        let pos = tails.partition_point(|&(n, _)| n < number);
        if pos > 0 {
            previous[i] = Some(tails[pos - 1].1);
        }
        if pos == tails.len() {
            tails.push((number, i));
        } else {
            tails[pos] = (number, i);
        }
    }
    let mut selected = vec![false; headings.len()];
    let mut current = tails.last().map(|&(_, i)| i);
    while let Some(i) = current {
        selected[i] = true;
        current = previous[i];
    }
    selected
}

fn merge_short(text: &str, headings: &mut Vec<Heading<'_>>) {
    const MAX_THRESHOLD: usize = 200;
    if headings.len() < 2 {
        return;
    }
    let body_chars = |start, end| {
        text[start..end]
            .split_once('\n')
            .map_or("", |(_, body)| body)
            .chars()
            .filter(|c| !c.is_whitespace())
    };
    // 只有下一章能触发合并。前面每章都已达到上限时，平均长度不会改变结果。
    if headings.windows(2).all(|pair| {
        body_chars(pair[0].offset, pair[1].offset)
            .nth(MAX_THRESHOLD - 1)
            .is_some()
    }) {
        return;
    }
    let divisor = headings.len() * 4;
    let cap = MAX_THRESHOLD * divisor;
    let mut lengths = Vec::with_capacity(headings.len());
    let mut total = 0;
    for (i, h) in headings.iter().enumerate() {
        let end = headings.get(i + 1).map_or(text.len(), |next| next.offset);
        let limit = cap.saturating_sub(total).max(MAX_THRESHOLD);
        let length = body_chars(h.offset, end)
            .take(limit)
            .map(char::len_utf16)
            .sum::<usize>();
        total += length;
        lengths.push(length);
    }
    let threshold = (total / divisor).min(MAX_THRESHOLD);
    if threshold == 0 {
        return;
    }
    let selected = numbered_sequence(headings);
    let mut last_index = 0;
    let mut result: Vec<Heading<'_>> = Vec::new();
    let mut length = 0;
    for (i, (heading, body)) in headings.drain(..).zip(lengths).enumerate() {
        if length < threshold
            && let Some(prev) = result.last()
        {
            if (prev.number.is_some() && prev.number == heading.number)
                || (selected[last_index] && !selected[i])
            {
                length += body;
                continue;
            }
            result.pop();
        }
        last_index = i;
        result.push(heading);
        length = body;
    }
    *headings = result;
}

fn fill_gaps<'a>(headings: &mut Vec<Heading<'a>>, glued: Vec<Heading<'a>>) {
    if glued.is_empty() {
        return;
    }
    let mut remaining = glued.into_iter().peekable();
    let mut recovered = Vec::new();
    let mut lower = 0;
    let anchors = headings.iter().filter_map(|h| Some((h.offset, h.number?)));
    for (end, next) in anchors.chain([(usize::MAX, 0)]) {
        let bounded = next > lower;
        let mut candidates = Vec::new();
        while let Some(h) = remaining.next_if(|h| h.offset < end) {
            if h.number
                .is_some_and(|n| n > lower && (!bounded || n < next))
            {
                candidates.push(h);
            }
        }
        let selected = numbered_sequence(&candidates);
        let mut last = lower;
        for (heading, keep) in candidates.into_iter().zip(selected) {
            if keep {
                let n = heading.number.expect("候选章节均有编号");
                if !bounded && n - last > 20 {
                    break;
                }
                recovered.push(heading);
                last = n;
            }
        }
        lower = next;
        if remaining.peek().is_none() {
            break;
        }
    }
    headings.extend(recovered);
    headings.sort_unstable_by_key(|h| h.offset);
}
