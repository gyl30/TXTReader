use super::{BookError, HORIZONTAL_SPACE, UNICODE_SPACE, UNICODE_WORD};
use std::{fmt::Write, str::Chars};

enum Endpoint {
    None,
    Literal,
    Set,
    AfterDash,
}

pub(super) struct Class {
    start: usize,
    endpoint: Endpoint,
    unfolded: String,
    unicode: bool,
    fold: bool,
}

impl Class {
    pub fn open(out: &mut String, chars: &mut Chars<'_>, unicode: bool, fold: bool) -> Self {
        let start = out.len();
        out.push('[');
        if chars.as_str().starts_with('^') {
            chars.next();
            out.push('^');
        }
        let mut class = Self {
            start,
            endpoint: Endpoint::None,
            unfolded: String::new(),
            unicode,
            fold,
        };
        if chars.as_str().starts_with(']') {
            chars.next();
            class.literal();
            out.push_str(r"\]");
        }
        class
    }

    pub fn literal(&mut self) {
        self.endpoint = match self.endpoint {
            Endpoint::AfterDash => Endpoint::None,
            _ => Endpoint::Literal,
        };
    }

    fn set(&mut self) -> Result<(), BookError> {
        if matches!(self.endpoint, Endpoint::AfterDash) {
            return Err(invalid_range());
        }
        self.endpoint = Endpoint::Set;
        Ok(())
    }

    pub fn pending_len(&self) -> usize {
        self.unfolded.len()
    }

    pub fn property_output<'a>(&'a mut self, out: &'a mut String) -> &'a mut String {
        if self.fold { &mut self.unfolded } else { out }
    }

    pub fn consume_escape(&mut self, escape: char) -> Result<bool, BookError> {
        match escape {
            'd' | 'D' | 's' | 'S' | 'w' | 'W' | 'h' | 'H' | 'v' | 'V' | 'p' | 'P' => {
                self.set()?;
                if self.fold && !self.unicode && matches!(escape, 'w' | 'W') {
                    self.unfolded.push_str(if escape == 'w' {
                        "[:word:]"
                    } else {
                        "[:^word:]"
                    });
                    return Ok(true);
                }
            }
            'Q' | 'E' => {}
            _ => self.literal(),
        }
        Ok(false)
    }

    pub fn push(
        &mut self,
        c: char,
        chars: &mut Chars<'_>,
        out: &mut String,
    ) -> Result<(), BookError> {
        if c == '['
            && let Some((name, tail)) = posix_name(chars.as_str())
        {
            self.set()?;
            let (negated, name) = name.strip_prefix('^').map_or(("", name), |n| ("^", n));
            let property = posix_property(name)?;
            if self.unicode
                && let Some(class) = property
            {
                write!(self.property_output(out), "[{negated}{class}]").unwrap();
            } else if self.fold {
                let name = if matches!(name, "upper" | "lower") {
                    "alpha"
                } else {
                    name
                };
                write!(self.unfolded, "[:{negated}{name}:]").unwrap();
            } else {
                write!(out, "[:{negated}{name}:]").unwrap();
            }
            *chars = tail.chars();
            return Ok(());
        }
        if c == '-' && !chars.as_str().starts_with(']') {
            match self.endpoint {
                Endpoint::Set => return Err(invalid_range()),
                Endpoint::Literal => {
                    self.endpoint = Endpoint::AfterDash;
                    out.push('-');
                    return Ok(());
                }
                _ => {}
            }
        }
        self.literal();
        if c.is_whitespace() || matches!(c, '[' | '&' | '~' | '#' | '^' | '-') {
            write!(out, r"\x{{{:x}}}", c as u32).unwrap();
        } else {
            out.push(c);
        }
        Ok(())
    }

    pub fn close(self, out: &mut String) {
        if self.unfolded.is_empty() {
            out.push(']');
            return;
        }
        // PCRE2 在 (?i) 下折叠显式字符范围，保留 ASCII 类和 Unicode 属性的边界。
        let body = out.split_off(self.start + 1);
        out.pop();
        let unfolded = self.unfolded;
        match body.as_str() {
            "" | "^" => write!(out, "(?-i:[{body}{unfolded}])"),
            _ if body.starts_with('^') => {
                write!(out, "(?:(?![{}])(?-i:[^{unfolded}]))", &body[1..])
            }
            _ => write!(out, "(?:[{body}]|(?-i:[{unfolded}]))"),
        }
        .unwrap();
    }
}

fn invalid_range() -> BookError {
    BookError::Rule("字符范围的端点必须是单个字符".into())
}

fn posix_property(name: &str) -> Result<Option<&'static str>, BookError> {
    Ok(match name {
        "alpha" => Some(r"\p{L}"),
        "alnum" => Some(r"\p{L}\p{N}"),
        "digit" => Some(r"\p{Nd}"),
        "space" => Some(UNICODE_SPACE),
        "blank" => Some(HORIZONTAL_SPACE),
        "word" => Some(UNICODE_WORD),
        "punct" => Some(r"\p{P}[:punct:]"),
        "cntrl" => Some(r"\p{Cc}"),
        "graph" => Some(r"[^\p{Z}\p{Cc}\p{Cn}\p{Co}\x{061c}\x{180e}\x{2066}-\x{2069}]"),
        "print" => Some(r"[^\p{Zl}\p{Zp}\p{Cc}\p{Cn}\p{Co}\x{061c}\x{2066}-\x{2069}]"),
        "lower" => Some(r"\p{Ll}"),
        "upper" => Some(r"\p{Lu}"),
        "ascii" | "xdigit" => None,
        _ => return Err(BookError::Rule(format!("未知的 POSIX 字符类：{name}"))),
    })
}

fn posix_name(rest: &str) -> Option<(&str, &str)> {
    let body = rest.strip_prefix(':')?;
    let end = body.find([':', ']', '[', '\\'])?;
    Some((&body[..end], body[end..].strip_prefix(":]")?))
}
