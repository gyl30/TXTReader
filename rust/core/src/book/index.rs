use super::{BookError, Chapter, MAX_CHAPTERS};
use regex::Regex;
use std::sync::LazyLock;

const NUMBER: &str = "[0-9０-９零〇一二两三四五六七八九十百千万]+";
static HEADING: LazyLock<Regex> = LazyLock::new(|| {
    let prefix = r"(?:.{0,30}?[ \t　卷部集篇】》\])）:：·.、])?";
    let special = r"(?:序章|楔子|引子|尾声|终章|后记|番外篇?[0-9０-９一二三四五六七八九十]{0,3})(?:[ \t　:：].{0,30})?$";
    Regex::new(&format!(
        r"^(?:{prefix}第({NUMBER})章|\s*(?:第{NUMBER}回(?:[ \t　:：]|$)|{special}))"
    ))
    .expect("内置章节规则有效")
});

static GLUED: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(&format!(r"第({NUMBER})章(.{{0,30}})$")).expect("内置连写规则有效")
});

struct Heading<'a> {
    offset: usize,
    title: &'a str,
    number: Option<u32>,
}

pub fn chapters(text: &str, rule: &str) -> Result<Vec<Chapter>, BookError> {
    let custom = (!rule.is_empty()).then(|| Regex::new(rule)).transpose()?;
    let mut headings = Vec::new();
    let mut glued = Vec::new();
    let mut offset = 0;
    for line in text.split_inclusive('\n') {
        let body = line.trim_end_matches('\n');
        if let Some(rule) = &custom {
            if let Some(m) = rule.find(body).filter(|m| !m.as_str().trim().is_empty()) {
                headings.push(Heading {
                    offset: offset + m.start(),
                    title: m.as_str().trim(),
                    number: None,
                });
            }
        } else if let Some(caps) = HEADING.captures(body) {
            let number = caps.get(1).and_then(|m| parse_number(m.as_str()));
            let title = body.trim();
            let repeated = headings.last().is_some_and(|prev| {
                (prev.title == title || (number.is_some() && prev.number == number))
                    && text[prev.offset..offset].chars().nth(49).is_none()
            });
            if !repeated {
                headings.push(Heading {
                    offset,
                    title,
                    number,
                });
            }
        } else if let Some(caps) = GLUED.captures(body)
            && !caps[2].starts_with([
                '。', '，', '、', '；', '？', '！', '…', '”', '’', '》', '）',
            ])
            && !caps[2].trim_end().ends_with(['。', '，', '、', '；'])
            && let Some(number) = parse_number(&caps[1])
        {
            let m = caps.get(0).expect("已匹配连写标题");
            glued.push(Heading {
                offset: offset + m.start(),
                title: m.as_str().trim(),
                number: Some(number),
            });
        }
        offset += line.len();
        if headings.len() + glued.len() > MAX_CHAPTERS {
            return Err(BookError::TooManyChapters);
        }
    }
    if custom.is_none() {
        merge_short(text, &mut headings);
        fill_gaps(&mut headings, glued);
    }
    match headings.first_mut() {
        None => headings.push(Heading {
            offset: 0,
            title: "[全文]",
            number: None,
        }),
        Some(first) if text[..first.offset].trim().is_empty() => first.offset = 0,
        Some(_) => headings.insert(
            0,
            Heading {
                offset: 0,
                title: "[前言]",
                number: None,
            },
        ),
    }
    Ok(headings
        .into_iter()
        .map(|h| Chapter {
            offset: h.offset,
            title: h.title.chars().take(160).collect(),
        })
        .collect())
}

fn parse_number(s: &str) -> Option<u32> {
    let (mut total, mut section, mut n) = (0u32, 0u32, 0u32);
    for ch in s.chars() {
        match ch {
            '万' => {
                total = (total + section + n).max(1).checked_mul(10000)?;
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
                n = n * 10 + digit;
            }
        }
        if total.max(section).max(n) > 100_000_000 {
            return None;
        }
    }
    Some(total + section + n)
}

fn numbered_sequence(headings: &[Heading<'_>]) -> Vec<bool> {
    let mut tails = Vec::<(u32, usize)>::new();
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
    if headings.len() < 2 {
        return;
    }
    let lengths: Vec<_> = headings
        .iter()
        .enumerate()
        .map(|(i, h)| {
            let end = headings.get(i + 1).map_or(text.len(), |next| next.offset);
            text[h.offset..end].split_once('\n').map_or(0, |(_, body)| {
                body.chars().filter(|c| !c.is_whitespace()).count()
            })
        })
        .collect();
    let threshold = (lengths.iter().sum::<usize>() / lengths.len() / 4).min(200);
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

fn fill_gaps<'a>(headings: &mut Vec<Heading<'a>>, mut glued: Vec<Heading<'a>>) {
    if glued.is_empty() {
        return;
    }
    let mut anchors = headings
        .iter()
        .filter_map(|h| Some((h.offset, h.number?)))
        .peekable();
    let mut lower = 0;
    glued.retain(|heading| {
        while let Some((_, number)) = anchors.next_if(|&(offset, _)| offset < heading.offset) {
            lower = number;
        }
        let Some(n) = heading.number else {
            return false;
        };
        let upper = anchors.peek().map(|&(_, n)| n).filter(|&n| n > lower);
        if n > lower && n <= upper.map_or(lower + 20, |n| n - 1) {
            lower = n;
            true
        } else {
            false
        }
    });
    headings.extend(glued);
    headings.sort_unstable_by_key(|h| h.offset);
}
