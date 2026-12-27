use super::BookError;
use std::fmt::Write;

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

const UNICODE_WORD: &str = r"\p{L}\p{N}_";

fn unicode_property(name: &str) -> Option<&'static str> {
    match name {
        "alpha" => Some(r"\p{L}"),
        "alnum" | "Xan" => Some(r"\p{L}\p{N}"),
        "digit" => Some(r"\p{Nd}"),
        "space" | "Xsp" | "Xps" => Some(r"\s"),
        "word" | "Xwd" => Some(UNICODE_WORD),
        "Xuc" => Some(r"$@`\x{a0}-\x{10ffff}"),
        "L&" => Some(r"\p{LC}"),
        "punct" => Some(r"\p{P}[:punct:]"),
        "cntrl" => Some(r"\p{Cc}"),
        "graph" => Some(r"[^\p{Z}\p{Cc}\p{Cn}\p{Co}\x{061c}\x{180e}\x{2066}-\x{2069}]"),
        "print" => Some(r"[^\p{Zl}\p{Zp}\p{Cc}\p{Cn}\p{Co}\x{061c}\x{2066}-\x{2069}]"),
        "lower" => Some(r"\p{Ll}"),
        "upper" => Some(r"\p{Lu}"),
        _ => None,
    }
}

fn posix_class<'a>(
    rest: &'a str,
    unicode: bool,
    out: &mut String,
    ascii: Option<&mut String>,
) -> Option<&'a str> {
    let body = rest.strip_prefix(':')?;
    let name = body.strip_prefix('^').unwrap_or(body);
    let end = name.find(|c: char| !c.is_ascii_lowercase())?;
    let tail = name[end..].strip_prefix(":]")?;
    let name = &name[..end];
    let negated = if body.starts_with('^') { "^" } else { "" };
    if unicode && let Some(class) = unicode_property(name) {
        write!(out, "[{negated}{class}]").unwrap();
    } else if let Some(ascii) = ascii {
        let name = match name {
            "upper" | "lower" => "alpha",
            name => name,
        };
        write!(ascii, "[:{negated}{name}:]").unwrap();
    } else {
        out.push('[');
        out.push_str(&rest[..rest.len() - tail.len()]);
    }
    Some(tail)
}

// PCRE2 在 (?i) 下折叠显式字符范围，ASCII 内置类别仍只匹配 ASCII。
fn finish_class(pattern: &mut String, start: usize, ascii: &str) {
    let body = pattern.split_off(start + 1);
    pattern.pop();
    match body.as_str() {
        "" | "^" => write!(pattern, "(?-i:[{body}{ascii}])"),
        _ if body.starts_with('^') => write!(pattern, "(?:(?![{}])(?-i:[^{ascii}]))", &body[1..]),
        _ => write!(pattern, "(?:[{body}]|(?-i:[{ascii}]))"),
    }
    .unwrap();
}

fn case_option(rest: &str, fold: bool) -> (bool, bool) {
    let Some(flags) = rest.strip_prefix('?') else {
        return (fold, false);
    };
    let n = flags
        .bytes()
        .take_while(|c| matches!(c, b'i' | b's' | b'm' | b'x' | b'U' | b'-'))
        .count();
    let (flags, tail) = flags.split_at(n);
    let (on, off) = flags.split_once('-').unwrap_or((flags, ""));
    let enabled = (fold || on.contains('i')) && !off.contains('i');
    (enabled, tail.starts_with(')'))
}

fn is_character_code(escape: char, rest: &str) -> bool {
    match escape {
        'N' => matches!(rest.as_bytes(), [b'{', c, ..] if !c.is_ascii_digit()),
        _ => true,
    }
}

fn character_code(escape: char, chars: &mut std::str::Chars<'_>) -> Result<u32, BookError> {
    let invalid = || BookError::Rule("无效的字符编码转义".into());
    if escape == 'c' {
        let c = chars
            .next()
            .filter(|c| matches!(c, ' '..='~'))
            .ok_or_else(invalid)?;
        return Ok(c.to_ascii_uppercase() as u32 ^ 0x40);
    }
    let rest = chars.as_str();
    let radix = if matches!(escape, '0' | 'o') { 8 } else { 16 };
    let (digits, tail) = if escape == '0' || (escape == 'x' && !rest.starts_with('{')) {
        // PCRE2 的短十六进制和以 0 开头的八进制都最多再读两位。
        let n = rest
            .chars()
            .take(2)
            .take_while(|c| c.is_digit(radix))
            .count();
        rest.split_at(n)
    } else {
        let prefix = if escape == 'N' { "{U+" } else { "{" };
        rest.strip_prefix(prefix)
            .and_then(|body| body.split_once('}'))
            .filter(|(digits, _)| !digits.is_empty() && digits.chars().all(|c| c.is_digit(radix)))
            .ok_or_else(invalid)?
    };
    *chars = tail.chars();
    if digits.is_empty() {
        return Ok(0);
    }
    u32::from_str_radix(digits, radix)
        .ok()
        .filter(|&n| char::from_u32(n).is_some())
        .ok_or_else(invalid)
}

fn counted_repeat(rest: &str) -> Result<Option<&str>, BookError> {
    let invalid = || BookError::Rule("量词范围无效".into());
    let tail = rest.trim_start_matches(|c: char| c.is_ascii_digit());
    let min = &rest[..rest.len() - tail.len()];
    if min.is_empty() {
        return Ok(None);
    }
    let (max, tail) = if let Some(end) = tail.strip_prefix(',') {
        let tail = end.trim_start_matches(|c: char| c.is_ascii_digit());
        (&end[..end.len() - tail.len()], tail)
    } else {
        ("", tail)
    };
    let Some(tail) = tail.strip_prefix('}') else {
        return Ok(None);
    };
    let min = min.parse::<u16>().map_err(|_| invalid())?;
    if !max.is_empty() && max.parse::<u16>().map_err(|_| invalid())? < min {
        return Err(invalid());
    }
    Ok(Some(tail))
}

fn repeat_suffix(rest: &str) -> Result<&str, BookError> {
    let tail = rest.strip_prefix(['+', '?']).unwrap_or(rest);
    if tail.starts_with(['+', '*', '?'])
        || (tail.starts_with('{') && counted_repeat(&tail[1..])?.is_some())
    {
        return Err(BookError::Rule("量词重复".into()));
    }
    Ok(tail)
}

// QRegularExpression 启用 UTF，但默认未启用 PCRE2_UCP。fancy-regex 的 \h 表示十六进制数字。
fn chapter_pattern(mut rule: &str, engine: Engine) -> Result<String, BookError> {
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
    let mut class_start = None;
    let mut ascii = String::new();
    let mut fold = false;
    let mut groups = Vec::new();
    while let Some(c) = chars.next() {
        let in_class = class_start.is_some();
        if pattern.len() + ascii.len() >= PATTERN_LIMIT {
            return Err(BookError::Rule("规则过长".into()));
        }
        if c != '\\' {
            match c {
                '(' if !in_class => {
                    let (enabled, global) = case_option(chars.as_str(), fold);
                    groups.push(if global { enabled } else { fold });
                    fold = enabled;
                }
                ')' if !in_class => fold = groups.pop().unwrap_or_default(),
                '[' if !in_class => {
                    class_start = Some(pattern.len());
                    pattern.push('[');
                    if chars.as_str().starts_with('^') {
                        chars.next();
                        pattern.push('^');
                    }
                    if chars.as_str().starts_with(']') {
                        chars.next();
                        pattern.push_str(r"\]");
                    }
                    continue;
                }
                '[' => {
                    if let Some(tail) = posix_class(
                        chars.as_str(),
                        unicode,
                        &mut pattern,
                        fold.then_some(&mut ascii),
                    ) {
                        chars = tail.chars();
                        continue;
                    }
                    pattern.push('\\');
                }
                '*' | '+' | '?' | '{' if !in_class => {
                    let rest = chars.as_str();
                    let counted = c == '{'
                        && rest
                            .as_bytes()
                            .first()
                            .is_some_and(|c| c.is_ascii_digit() || *c == b',');
                    if c != '{' || counted {
                        let tail = if counted {
                            counted_repeat(rest)?
                        } else {
                            Some(rest)
                        };
                        if let Some(tail) = tail {
                            let tail = repeat_suffix(tail)?;
                            pattern.push(c);
                            pattern.push_str(&rest[..rest.len() - tail.len()]);
                            chars = tail.chars();
                            continue;
                        }
                        pattern.push('\\');
                    }
                }
                '^' | '$' if !in_class && chars.as_str().starts_with(['*', '+', '?']) => {
                    return Err(BookError::Rule("行首或行尾不能重复".into()));
                }
                ']' => {
                    if let Some(start) = class_start.take()
                        && !ascii.is_empty()
                    {
                        finish_class(&mut pattern, start, &ascii);
                        ascii.clear();
                        continue;
                    }
                }
                '&' | '~' | '#' | '^' if in_class => pattern.push('\\'),
                c if c.is_whitespace() && (in_class || !c.is_ascii()) => {
                    write!(&mut pattern, r"\x{{{:x}}}", c as u32).unwrap();
                    continue;
                }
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
            'X' if !in_class && matches!(engine, Engine::Fancy) => GRAPHEME,
            'p' | 'P' => {
                let rest = chars.as_str();
                let property = rest.strip_prefix('{').and_then(|body| {
                    body.get(..3)
                        .and_then(|s| s.strip_suffix('}'))
                        .or_else(|| body.get(..4).and_then(|s| s.strip_suffix('}')))
                });
                if let Some(name) = property
                    && (name.starts_with('X') || name == "L&")
                    && let Some(class) = unicode_property(name)
                {
                    let negated = if escape == 'P' { "^" } else { "" };
                    write!(&mut pattern, "[{negated}{class}]").unwrap();
                    chars = rest[name.len() + 2..].chars();
                } else {
                    pattern.push('\\');
                    pattern.push(escape);
                }
                continue;
            }
            '0' | 'c' | 'o' | 'N' | 'x' if is_character_code(escape, chars.as_str()) => {
                let code = character_code(escape, &mut chars)?;
                write!(&mut pattern, r"\x{{{code:x}}}").unwrap();
                continue;
            }
            'h' => r"[\t\p{Zs}\x{180e}]",
            'H' => r"[^\t\p{Zs}\x{180e}]",
            'v' => r"[\x0a-\x0d\x{85}\x{2028}\x{2029}]",
            'V' => r"[^\x0a-\x0d\x{85}\x{2028}\x{2029}]",
            'd' if !unicode => "[0-9]",
            'D' if !unicode => "[^0-9]",
            's' if !unicode => "[[:space:]]",
            'S' if !unicode => "[[:^space:]]",
            'w' if !unicode && !in_class => "(?-i:[[:word:]])",
            'W' if !unicode && !in_class => "(?-i:[[:^word:]])",
            'w' | 'W' if !unicode && fold => {
                ascii.push_str(if escape == 'w' {
                    "[:word:]"
                } else {
                    "[:^word:]"
                });
                continue;
            }
            'w' if !unicode => "[[:word:]]",
            'W' if !unicode => "[[:^word:]]",
            'w' | 'W' => {
                let negated = if escape == 'W' { "^" } else { "" };
                write!(&mut pattern, "[{negated}{UNICODE_WORD}]").unwrap();
                continue;
            }
            'b' | 'B' if !in_class && !unicode && matches!(engine, Engine::Regex) => {
                if escape == 'b' {
                    r"(?-u:\b)"
                } else {
                    r"(?-u:\B)"
                }
            }
            'b' | 'B' if !in_class => {
                let word = if unicode { UNICODE_WORD } else { "[:word:]" };
                let (left, right) = if escape == 'b' {
                    ('!', '=')
                } else {
                    ('=', '!')
                };
                write!(
                    &mut pattern,
                    "(?-i:(?<{left}[{word}])(?=[{word}])|(?<{right}[{word}])(?![{word}]))"
                )
                .unwrap();
                continue;
            }
            'u' | 'U' => {
                return Err(BookError::Rule(r"Unicode 字符请使用 \x{...}".into()));
            }
            'Z' if !in_class => r"(?=\n?\z)",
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

fn linear_regex(rule: &str) -> Result<Option<regex::Regex>, BookError> {
    // regex 将连续量词嵌套，fancy-regex 才能按 PCRE2 的占有量词语义处理。
    if rule
        .as_bytes()
        .windows(2)
        .any(|pair| matches!(pair, [b'*' | b'+' | b'?' | b'}', b'+' | b'*']))
    {
        return Ok(None);
    }
    let pattern = chapter_pattern(rule, Engine::Regex)?;
    match regex::RegexBuilder::new(&pattern).multi_line(true).build() {
        Ok(re) => Ok(Some(re)),
        Err(regex::Error::Syntax(_)) => Ok(None),
        Err(e) => Err(BookError::Rule(e.to_string())),
    }
}

pub(super) fn for_each_match<'a>(
    text: &'a str,
    rule: &str,
    mut append: impl FnMut(usize, &'a str) -> Result<(), BookError>,
) -> Result<(), BookError> {
    match linear_regex(rule)? {
        Some(re) => {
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
        None => {
            if let Some(re) = nonempty_pattern(rule)? {
                for m in re.find_iter(text) {
                    let m = m.map_err(|e| BookError::Rule(e.to_string()))?;
                    append(m.start(), m.as_str())?;
                }
            }
        }
    }
    Ok(())
}
