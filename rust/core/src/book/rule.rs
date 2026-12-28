mod class;
use super::BookError;
use class::Class;
use std::{collections::HashSet, fmt::Write, sync::LazyLock};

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

const HORIZONTAL_SPACE: &str = r"\t\p{Zs}\x{180e}";
const UNICODE_SPACE: &str = r"\s\x{180e}";
const UNICODE_WORD: &str = r"\p{L}\p{N}_";

#[derive(Clone, Copy)]
pub(super) enum Rule<'a> {
    Input(&'a str),
    Saved(&'a str),
}

impl<'a> Rule<'a> {
    pub fn text(self) -> &'a str {
        match self {
            Self::Input(text) | Self::Saved(text) => text,
        }
    }
}

// Qt 6.2.4 (PCRE2 10.39) 的类别缩写和文字系统名称区分大小写。
// 旧版 Rust 保存的规则可能使用宽松别名，重新打开时仍交给原引擎解析。
static QT_PROPERTIES: LazyLock<HashSet<&str>> = LazyLock::new(|| {
    include_str!("rule/properties.txt")
        .split_ascii_whitespace()
        .collect()
});

fn unicode_property(rule: Rule<'_>, name: &str) -> Result<Option<&'static str>, BookError> {
    Ok(match name {
        "Xan" => Some(r"\p{L}\p{N}"),
        "Xsp" | "Xps" => Some(UNICODE_SPACE),
        "Xwd" => Some(UNICODE_WORD),
        "Xuc" => Some(r"$@`\x{a0}-\x{10ffff}"),
        "L&" => Some(r"\p{LC}"),
        "Unknown" => Some(r"\p{Cn}\p{Co}"),
        _ if matches!(rule, Rule::Saved(_)) || QT_PROPERTIES.contains(name) => None,
        _ => return Err(BookError::Rule("无效的 Unicode 属性名".into())),
    })
}

#[derive(Clone, Copy, Default)]
struct Options {
    fold: bool,
    extended: bool,
}

fn group_options(rest: &str, current: Options) -> (Options, bool) {
    let Some(flags) = rest.strip_prefix('?') else {
        return (current, false);
    };
    let n = flags
        .bytes()
        .take_while(|c| matches!(c, b'i' | b's' | b'm' | b'x' | b'U' | b'-'))
        .count();
    let (flags, tail) = flags.split_at(n);
    let (on, off) = flags.split_once('-').unwrap_or((flags, ""));
    let enabled = |flag: char, was| (was || on.contains(flag)) && !off.contains(flag);
    let options = Options {
        fold: enabled('i', current.fold),
        extended: enabled('x', current.extended),
    };
    (options, tail.starts_with(')'))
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

fn skip_ignored(mut rest: &str, extended: bool) -> Result<&str, BookError> {
    loop {
        if extended {
            rest = rest.trim_start_matches(|c: char| c.is_ascii_whitespace() || c == '\x0b');
            if rest.starts_with('#') {
                rest = rest.split_once('\n').map_or("", |(_, tail)| tail);
                continue;
            }
        }
        let Some(body) = rest.strip_prefix("(?#") else {
            return Ok(rest);
        };
        let (_, tail) = body
            .split_once(')')
            .ok_or_else(|| BookError::Rule("注释缺少右括号".into()))?;
        rest = tail;
    }
}

fn starts_repeat(rest: &str) -> Result<bool, BookError> {
    Ok(rest.starts_with(['+', '*', '?'])
        || (rest.starts_with('{') && counted_repeat(&rest[1..])?.is_some()))
}

fn check_anchor(rest: &str, options: Options) -> Result<(), BookError> {
    if starts_repeat(skip_ignored(rest, options.extended)?)? {
        return Err(BookError::Rule("定位符不能重复".into()));
    }
    Ok(())
}

fn repeat_suffix<'a>(
    rest: &'a str,
    extended: bool,
    out: &mut String,
) -> Result<&'a str, BookError> {
    let mut tail = skip_ignored(rest, extended)?;
    if let Some(next) = tail.strip_prefix(['+', '?']) {
        out.push_str(&tail[..1]);
        tail = skip_ignored(next, extended)?;
    }
    if starts_repeat(tail)? {
        return Err(BookError::Rule("量词重复".into()));
    }
    Ok(tail)
}

// QRegularExpression 启用 UTF，但默认未启用 PCRE2_UCP。fancy-regex 的 \h 表示十六进制数字。
fn chapter_pattern(source: Rule<'_>, engine: Engine) -> Result<String, BookError> {
    let mut rule = source.text();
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
    let mut class: Option<Class> = None;
    let mut options = Options::default();
    let mut groups = Vec::new();
    while !chars.as_str().is_empty() {
        let in_class = class.is_some();
        if pattern.len() + class.as_ref().map_or(0, Class::pending_len) >= PATTERN_LIMIT {
            return Err(BookError::Rule("规则过长".into()));
        }
        if !in_class {
            let rest = chars.as_str();
            let tail = skip_ignored(rest, options.extended)?;
            if tail.len() != rest.len() {
                // 保留词法边界，避免把 \1 和注释后的 0 合成 \10。
                pattern.push_str(if options.extended { " " } else { "(?#)" });
                chars = tail.chars();
                continue;
            }
        }
        let c = chars.next().unwrap();
        if c != '\\' {
            if c == ']'
                && let Some(finished) = class.take()
            {
                finished.close(&mut pattern);
                continue;
            }
            if let Some(class) = &mut class {
                class.push(c, &mut chars, &mut pattern)?;
                continue;
            }
            match c {
                '(' => {
                    let rest = chars.as_str();
                    let (next, global) = group_options(rest, options);
                    // PCRE2 的前后查找是原子的。fancy-regex 只允许把量词加在外层组上。
                    let atomic = matches!(engine, Engine::Fancy)
                        && ["?=", "?!", "?<=", "?<!"]
                            .iter()
                            .any(|prefix| rest.starts_with(prefix));
                    if atomic {
                        pattern.push_str("(?>");
                    }
                    groups.push((if global { next } else { options }, atomic));
                    options = next;
                }
                ')' => {
                    let (outer, atomic) = groups.pop().unwrap_or_default();
                    options = outer;
                    if atomic {
                        pattern.push(')');
                    }
                }
                '[' => {
                    class = Some(Class::open(&mut pattern, &mut chars, unicode, options.fold));
                    continue;
                }
                '*' | '+' | '?' | '{' => {
                    let rest = chars.as_str();
                    let tail = if c == '{' {
                        counted_repeat(rest)?
                    } else {
                        Some(rest)
                    };
                    if let Some(tail) = tail {
                        pattern.push(c);
                        pattern.push_str(&rest[..rest.len() - tail.len()]);
                        chars = repeat_suffix(tail, options.extended, &mut pattern)?.chars();
                        continue;
                    }
                    pattern.push('\\');
                }
                '^' | '$' => check_anchor(chars.as_str(), options)?,
                c if c.is_whitespace() && !c.is_ascii() => {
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
        if let Some(class) = &mut class
            && class.consume_escape(escape)?
        {
            continue;
        }
        if !in_class && matches!(escape, 'A' | 'z' | 'Z' | 'b' | 'B' | 'G' | 'K') {
            check_anchor(chars.as_str(), options)?;
        }
        let replacement = match escape {
            'X' if !in_class && matches!(engine, Engine::Fancy) => GRAPHEME,
            'p' | 'P' => {
                let rest = chars.as_str();
                let (name, tail) = if let Some(body) = rest.strip_prefix('{') {
                    body.split_once('}')
                        .ok_or_else(|| BookError::Rule("Unicode 属性缺少右括号".into()))?
                } else if rest.as_bytes().first().is_some_and(u8::is_ascii_alphabetic) {
                    rest.split_at(1)
                } else {
                    return Err(BookError::Rule("缺少 Unicode 属性".into()));
                };
                chars = tail.chars();
                let negative = (escape == 'P') ^ name.starts_with('^');
                let name = name.strip_prefix('^').unwrap_or(name);
                let out = match &mut class {
                    Some(class) => class.property_output(&mut pattern),
                    None => &mut pattern,
                };
                if options.fold && !in_class {
                    out.push_str("(?-i:");
                }
                if let Some(body) = unicode_property(source, name)? {
                    let negated = if negative { "^" } else { "" };
                    write!(out, "[{negated}{body}]").unwrap();
                } else {
                    let kind = if negative { 'P' } else { 'p' };
                    write!(out, r"\{kind}{{{name}}}").unwrap();
                }
                if options.fold && !in_class {
                    out.push(')');
                }
                continue;
            }
            '0' | 'c' | 'o' | 'N' | 'x' if is_character_code(escape, chars.as_str()) => {
                let code = character_code(escape, &mut chars)?;
                write!(&mut pattern, r"\x{{{code:x}}}").unwrap();
                continue;
            }
            's' if !unicode => "[[:space:]]",
            'S' if !unicode => "[[:^space:]]",
            'h' | 'H' | 's' | 'S' => {
                let space = if matches!(escape, 'h' | 'H') {
                    HORIZONTAL_SPACE
                } else {
                    UNICODE_SPACE
                };
                let negated = if escape.is_ascii_uppercase() { "^" } else { "" };
                write!(&mut pattern, "[{negated}{space}]").unwrap();
                continue;
            }
            'v' => r"[\x0a-\x0d\x{85}\x{2028}\x{2029}]",
            'V' => r"[^\x0a-\x0d\x{85}\x{2028}\x{2029}]",
            'd' if !unicode => "[0-9]",
            'D' if !unicode => "[^0-9]",
            'w' if !unicode && !in_class => "(?-i:[[:word:]])",
            'W' if !unicode && !in_class => "(?-i:[[:^word:]])",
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
                    if let Some(class) = &mut class {
                        class.literal();
                    }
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

fn nonempty_pattern(rule: Rule<'_>) -> Result<Option<fancy_regex::Regex>, BookError> {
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

fn linear_regex(rule: Rule<'_>) -> Result<Option<regex::Regex>, BookError> {
    // regex 将连续量词嵌套，fancy-regex 才能按 PCRE2 的占有量词语义处理。
    let pattern = chapter_pattern(rule, Engine::Regex)?;
    if pattern
        .as_bytes()
        .windows(2)
        .any(|pair| matches!(pair, [b'*' | b'+' | b'?' | b'}', b'+' | b'*']))
    {
        return Ok(None);
    }
    match regex::RegexBuilder::new(&pattern).multi_line(true).build() {
        Ok(re) => Ok(Some(re)),
        Err(regex::Error::Syntax(_)) => Ok(None),
        Err(e) => Err(BookError::Rule(e.to_string())),
    }
}

pub(super) fn for_each_match<'a>(
    text: &'a str,
    rule: Rule<'_>,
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
