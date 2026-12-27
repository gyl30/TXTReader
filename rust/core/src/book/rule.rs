use super::BookError;

const PATTERN_LIMIT: usize = 10 * 1024 * 1024;

// PCRE2 的 \X 是原子匹配，后续分支不能把组合标记、旗帜或连字拆开。
const GRAPHEME: &str = concat!(
    r"(?>\r\n|[\r\n\p{gcb=Control}]|\p{gcb=Prepend}*(?:",
    r"\p{gcb=L}*(?:\p{gcb=V}+|\p{gcb=LV}\p{gcb=V}*|\p{gcb=LVT})\p{gcb=T}*|",
    r"\p{gcb=L}+|\p{gcb=T}+|\p{gcb=RI}{2}|",
    r"\p{Extended_Pictographic}(?:\p{gcb=Extend}*\u{200d}\p{Extended_Pictographic})*|",
    r"[^\r\n\p{gcb=Control}])[\p{gcb=Extend}\p{gcb=SpacingMark}\u{200d}]*)",
);

enum Engine {
    Regex,
    Fancy,
}

// QRegularExpression 启用 UTF，但默认未启用 PCRE2_UCP。fancy-regex 的 \h 表示十六进制数字。
fn chapter_pattern(mut rule: &str, engine: Engine) -> Result<String, BookError> {
    use std::fmt::Write;

    let mut unicode = false;
    while let Some(rest) = rule
        .strip_prefix("(*UTF)")
        .or_else(|| rule.strip_prefix("(*UCP)"))
    {
        unicode |= rule.starts_with("(*UCP)");
        rule = rest;
    }

    let mut pattern = String::with_capacity(rule.len().min(PATTERN_LIMIT));
    let mut chars = rule.chars();
    let mut classes = 0usize;
    while let Some(c) = chars.next() {
        if pattern.len() >= PATTERN_LIMIT {
            return Err(BookError::Rule("规则过长".into()));
        }
        if c != '\\' {
            match c {
                '[' => classes += 1,
                ']' => classes = classes.saturating_sub(1),
                _ => {}
            }
            pattern.push(c);
            continue;
        }
        let Some(escape) = chars.next() else {
            pattern.push('\\');
            break;
        };
        let replacement = match escape {
            'X' if classes == 0 && matches!(engine, Engine::Fancy) => GRAPHEME,
            'h' => r"[\t\p{Zs}\x{180e}]",
            'H' => r"[^\t\p{Zs}\x{180e}]",
            'v' => r"[\x0a-\x0d\x{85}\x{2028}\x{2029}]",
            'V' => r"[^\x0a-\x0d\x{85}\x{2028}\x{2029}]",
            'd' if !unicode => "[0-9]",
            'D' if !unicode => "[^0-9]",
            's' if !unicode => "[[:space:]]",
            'S' if !unicode => "[[:^space:]]",
            'w' if !unicode => "[[:word:]]",
            'W' if !unicode => "[[:^word:]]",
            'b' | 'B' if classes == 0 && !unicode => match (&engine, escape) {
                (Engine::Regex, 'b') => r"(?-u:\b)",
                (Engine::Regex, _) => r"(?-u:\B)",
                (Engine::Fancy, 'b') => {
                    r"(?:(?<![[:word:]])(?=[[:word:]])|(?<=[[:word:]])(?![[:word:]]))"
                }
                (Engine::Fancy, _) => {
                    r"(?:(?<![[:word:]])(?![[:word:]])|(?<=[[:word:]])(?=[[:word:]]))"
                }
            },
            'Z' if classes == 0 => r"(?=\n?\z)",
            'Q' => {
                let rest = chars.as_str();
                let (literal, tail) = rest.split_once(r"\E").unwrap_or((rest, ""));
                for c in literal.chars() {
                    if pattern.len() >= PATTERN_LIMIT {
                        return Err(BookError::Rule("规则过长".into()));
                    }
                    write!(&mut pattern, r"\x{{{:x}}}", c as u32).unwrap();
                }
                chars = tail.chars();
                continue;
            }
            'E' => continue,
            _ => {
                pattern.push('\\');
                pattern.push(escape);
                continue;
            }
        };
        pattern.push_str(replacement);
    }
    Ok(pattern)
}

fn nonempty_pattern(rule: &str) -> Result<Option<fancy_regex::Regex>, BookError> {
    let pattern = chapter_pattern(rule, Engine::Fancy)?;
    match fancy_regex::RegexBuilder::new(&pattern)
        .find_not_empty(true)
        .multi_line(true)
        .backtrack_limit(1_000_000)
        .delegate_size_limit(PATTERN_LIMIT)
        .build()
    {
        Ok(re) => Ok(Some(re)),
        Err(fancy_regex::Error::CompileError(e))
            if matches!(*e, fancy_regex::CompileError::PatternCanNeverMatch) =>
        {
            Ok(None)
        }
        Err(e) => Err(BookError::Rule(e.to_string())),
    }
}

pub(super) fn for_each_match<'a>(
    text: &'a str,
    rule: &str,
    mut append: impl FnMut(usize, &'a str) -> Result<(), BookError>,
) -> Result<(), BookError> {
    let pattern = chapter_pattern(rule, Engine::Regex)?;
    match regex::RegexBuilder::new(&pattern).multi_line(true).build() {
        Ok(re) => {
            let mut pos = 0;
            let mut retry = None;
            while let Some(m) = re.find_at(text, pos) {
                if !m.is_empty() {
                    append(m.start(), m.as_str())?;
                    pos = m.end();
                    continue;
                }
                // Qt 在零宽匹配处先重试非空分支，再前进一个字符。
                let Some(next) = text[m.end()..].chars().next() else {
                    break;
                };
                if retry.is_none() {
                    retry = nonempty_pattern(rule)?;
                }
                let Some(retry) = &retry else { break };
                let input = fancy_regex::RegexInput::new(text)
                    .from_pos(m.end())
                    .anchored(true);
                if let Some(found) = retry
                    .find_input(input)
                    .map_err(|e| BookError::Rule(e.to_string()))?
                {
                    append(found.start(), found.as_str())?;
                    pos = found.end();
                } else {
                    pos = m.end() + next.len_utf8();
                }
            }
        }
        Err(regex::Error::Syntax(_)) => {
            if let Some(re) = nonempty_pattern(rule)? {
                for m in re.find_iter(text) {
                    let m = m.map_err(|e| BookError::Rule(e.to_string()))?;
                    append(m.start(), m.as_str())?;
                }
            }
        }
        Err(e) => return Err(BookError::Rule(e.to_string())),
    }
    Ok(())
}
