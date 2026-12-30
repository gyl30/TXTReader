mod decode;
mod index;
mod rule;
pub use index::chapters;

use std::{fs::File, path::Path};

use encoding_rs::Encoding;
use thiserror::Error;

/// Qt exposes its built-in expression in the rule editor. An empty stored
/// value keeps the automatic parser, including its heading heuristics.
pub const DEFAULT_CHAPTER_RULE: &str = concat!(
    r"^(?:(?:[^\r\n]{0,30}[ \t　卷部集篇】》\])）:：·.、])?",
    r"第[0-9０-９零〇一二两三四五六七八九十百千万]+章[^\r\n]*|[ \t　]*",
    r"(?:第[0-9０-９零〇一二两三四五六七八九十百千万]+回(?=[ \t　:：]|$)[^\r\n]*|",
    r"(?:序章|楔子|引子|尾声|终章|后记|番外篇?[0-9０-９一二三四五六七八九十]{0,3})",
    r"(?:[ \t　:：][^\r\n]{0,30})?$))",
);

pub fn editor_rule(saved: &str) -> &str {
    if saved.is_empty() {
        DEFAULT_CHAPTER_RULE
    } else {
        saved
    }
}

const MAX_BYTES: u64 = 128 * 1024 * 1024;
const MAX_CHAPTERS: usize = 100_000;

#[derive(Debug)]
pub struct Book {
    pub text: String,
    pub encoding: &'static str,
    pub chapters: Vec<Chapter>,
}

#[derive(Debug)]
pub struct Chapter {
    pub offset: usize,
    pub title: String,
    has_heading: bool,
}

impl Chapter {
    /// Bound text copied into each menu, bookmark and status label, even for a whole-book match.
    pub fn label(&self) -> &str {
        const MAX_LABEL_BYTES: usize = 4096;
        &self.title[..self.title.floor_char_boundary(MAX_LABEL_BYTES)]
    }

    /// The chapter index points to the source line, before any indentation.
    pub fn is_heading_at(&self, text: &str, start: usize) -> bool {
        self.has_heading
            && text
                .get(self.offset..start)
                .is_some_and(|prefix| prefix.chars().rev().all(char::is_whitespace))
    }
}

#[derive(Debug, Error)]
pub enum BookError {
    #[error("读取文件失败：{0}")]
    Read(#[from] std::io::Error),
    #[error("请选择普通文本文件")]
    Binary,
    #[error("文件没有正文")]
    Empty,
    #[error("文件大小超过 128 MiB")]
    TooLarge,
    #[error("章节规则无效：{0}")]
    Rule(String),
    #[error("识别到的章节超过 {MAX_CHAPTERS} 个，请缩小规则的匹配范围")]
    TooManyChapters,
}

impl Book {
    pub fn open(
        path: &Path,
        rule: &str,
        encoding: Option<&'static Encoding>,
    ) -> Result<Self, BookError> {
        let (text, encoding) = Self::read_text(path, encoding)?;
        let chapters = Self::saved_chapters(&text, rule)?;
        Ok(Self {
            text,
            encoding,
            chapters,
        })
    }

    pub(crate) fn saved_chapters(text: &str, rule: &str) -> Result<Vec<Chapter>, BookError> {
        index::collect_chapters(text, rule::Rule::Saved(rule))
    }

    pub(crate) fn read_text(
        path: &Path,
        encoding: Option<&'static Encoding>,
    ) -> Result<(String, &'static str), BookError> {
        if !path.metadata()?.is_file() {
            return Err(BookError::Binary);
        }
        let file = File::open(path)?;
        let size = file.metadata()?.len();
        if size > MAX_BYTES {
            return Err(BookError::TooLarge);
        }
        let (mut text, encoding) = decode::read(file, size as usize, encoding)?;
        if text.starts_with('\u{feff}') {
            text.remove(0);
        }
        if text.trim().is_empty() {
            return Err(BookError::Empty);
        }
        if memchr::memchr2(0, b'\r', text.as_bytes()).is_some() {
            if text.contains('\0') {
                return Err(BookError::Binary);
            }
            text = text.replace("\r\n", "\n").replace('\r', "\n");
        }
        Ok((text, encoding))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use encoding_rs::{BIG5, GB18030};
    use tempfile::NamedTempFile;

    fn open(bytes: &[u8]) -> Result<Book, BookError> {
        let file = NamedTempFile::new()?;
        std::fs::write(file.path(), bytes)?;
        Book::open(file.path(), "", None)
    }

    #[test]
    fn explicit_encoding_for_ambiguous_short_input() {
        let file = NamedTempFile::new().unwrap();
        std::fs::write(file.path(), [0xC4, 0xE3, 0xBA, 0xC3]).unwrap();
        let book = Book::open(file.path(), "", Some(GB18030)).unwrap();
        assert_eq!(book.text, "你好");
    }

    #[test]
    fn detects_short_east_asian_text_with_or_without_ascii_prefix() {
        for (enc, text) in [
            (encoding_rs::EUC_JP, "こんにちは世界"),
            (encoding_rs::EUC_KR, "안녕하세요 오늘은 날씨가 참 좋아요."),
            (GB18030, "你好"),
            (GB18030, "你好，世界"),
            (GB18030, "第一章 夜色"),
            (BIG5, "繁體中文"),
            (BIG5, "書本"),
        ] {
            for prefix in [String::new(), "=".repeat(5000)] {
                let input = format!("{prefix}{text}");
                let (bytes, _, errors) = enc.encode(&input);
                assert!(!errors);
                assert_eq!(open(&bytes).unwrap().text, input);
            }
        }
    }

    #[test]
    fn reads_seven_bit_japanese_without_changing_plain_ascii() {
        let text = "Chapter one\nこんにちは世界\n";
        let (bytes, _, errors) = encoding_rs::ISO_2022_JP.encode(text);
        assert!(!errors && bytes.is_ascii());
        let book = open(&bytes).unwrap();
        assert_eq!(book.text, text);
        assert_eq!(book.encoding, "ISO-2022-JP");
        for ascii in ["plain text", "\x1b[31mred\x1b[0m", "incomplete\x1b$"] {
            let book = open(ascii.as_bytes()).unwrap();
            assert_eq!(book.text, ascii);
            assert_eq!(book.encoding, "UTF-8");
        }
    }

    #[test]
    fn reads_shifted_chinese_and_korean_without_losing_ascii() {
        for (bytes, name, expected) in [
            (
                b"~{5ZR;UB~} ~{R9I+~}\r\n~{Dc:C#,J@=g!#~}".as_slice(),
                "HZ-GB-2312",
                "第一章 夜色\n你好，世界。",
            ),
            (b"hello ~{test~}", "HZ-GB-2312", "hello 翦篝"),
            (b"~{12~}", "HZ-GB-2312", "辈"),
            (
                b"Chapter one\n\x1b$)C\x0e>H3gGO<<?d\x0f \x0e?@4C@:\x0f \x0e3/>>0!\x0f \x0eB|\x0f \x0eAA>F?d\x0f.\n",
                "ISO-2022-KR",
                "Chapter one\n안녕하세요 오늘은 날씨가 참 좋아요.\n",
            ),
        ] {
            let book = open(bytes).unwrap();
            assert_eq!(book.text, expected);
            assert_eq!(book.encoding, name);
        }
    }

    #[test]
    fn leaves_invalid_ascii_markers_alone() {
        for ascii in [
            "foo ~{...~}",
            "~~{abcd~}",
            "~{Dc:C",
            "ASCII \x0e12\x0f text",
            "\x1b$)C\x0e>H3",
            "\x1b$)C hello",
        ] {
            let book = open(ascii.as_bytes()).unwrap();
            assert_eq!(book.text, ascii);
            assert_eq!(book.encoding, "UTF-8");
        }
    }

    #[test]
    fn detects_both_orders_of_utf16_without_bom_before_validating_utf8() {
        for text in [
            "第一章 阅读\n第二章 书页\n",
            "第一章 你好",
            "Chapter 1",
            "正文\n",
        ] {
            for bytes in [
                text.encode_utf16()
                    .flat_map(u16::to_le_bytes)
                    .collect::<Vec<_>>(),
                text.encode_utf16()
                    .flat_map(u16::to_be_bytes)
                    .collect::<Vec<_>>(),
            ] {
                assert_eq!(open(&bytes).unwrap().text, text);
            }
        }
    }

    #[test]
    fn skips_invalid_code_units_and_preserves_literal_replacement_characters() {
        for order in [u16::to_le_bytes, u16::to_be_bytes] {
            let bytes: Vec<_> = [0xfeff, 0x7532, 0xd800, 0x4e59, 0xdc00, 0xfffd]
                .into_iter()
                .flat_map(order)
                .chain([0])
                .collect();
            assert_eq!(open(&bytes).unwrap().text, "甲乙�");
        }
        let sentence = "夜色漸深，山間的風吹過竹林，他握緊了手中的長劍。\n".repeat(30);
        let (bytes, _, _) = GB18030.encode(&sentence);
        let damaged = [bytes.as_ref(), &[0xff], bytes.as_ref(), &[0xd2]].concat();
        assert_eq!(open(&damaged).unwrap().text, sentence.repeat(2));
    }

    #[test]
    fn decodes_chinese_text_after_ascii_header() {
        let text = format!(
            "{}\n第一章 開始\n{}",
            "=".repeat(5000),
            "夜色漸深，山間的風吹過竹林，他握緊了手中的長劍。\n".repeat(30)
        );
        for enc in [encoding_rs::GB18030, encoding_rs::BIG5] {
            let (bytes, _, errors) = enc.encode(&text);
            assert!(!errors);
            assert_eq!(open(&bytes).unwrap().text, text);
        }
    }

    #[test]
    fn strips_one_leading_marker_after_the_utf8_signature() {
        let repeated = "\u{feff}\u{feff}第一章 夜色\n甲\u{feff}乙";
        let utf8 = open(repeated.as_bytes()).unwrap();
        assert_eq!(utf8.text, "第一章 夜色\n甲\u{feff}乙");
        assert!(matches!(
            open("\u{feff}\u{feff}\r\n　".as_bytes()),
            Err(BookError::Empty)
        ));
        let expected = "\u{feff}第一章 夜色\n甲\u{feff}乙";
        for bytes in [
            format!("\u{feff}{repeated}").into_bytes(),
            repeated.encode_utf16().flat_map(u16::to_le_bytes).collect(),
            repeated
                .chars()
                .flat_map(|c| u32::from(c).to_be_bytes())
                .collect(),
        ] {
            assert_eq!(open(&bytes).unwrap().text, expected);
        }
        let (bytes, _, errors) = GB18030.encode("\u{feff}你好，世界。");
        assert!(!errors);
        assert_eq!(open(&bytes).unwrap().text, "你好，世界。");
    }

    #[test]
    fn damaged_utf8_keeps_a_replacement_for_each_bad_byte() {
        let bytes = [
            "\u{feff}前言".as_bytes(),
            b"\xe4\xb8\r\n",
            "第1章 甲\n正文�".as_bytes(),
            b"\xf0\x90\x91",
        ]
        .concat();
        let book = open(&bytes).unwrap();
        assert_eq!(book.text, "前言��\n第1章 甲\n正文����");
        assert_eq!(book.chapters[1].offset, "前言��\n".len());
    }

    #[test]
    fn normalizes_before_indexing() {
        let input = "\u{feff}简介😀\r\n第１章 风\r正文";
        for bytes in [
            input.as_bytes().to_vec(),
            input.encode_utf16().flat_map(u16::to_le_bytes).collect(),
            input.encode_utf16().flat_map(u16::to_be_bytes).collect(),
        ] {
            let book = open(&bytes).unwrap();
            assert_eq!(book.text, "简介😀\n第１章 风\n正文");
            assert_eq!(book.chapters[0].offset, 0);
            assert_eq!(book.chapters[1].offset, "简介😀\n".len());
        }
    }

    #[test]
    fn rejects_empty_binary_and_bad_rules() {
        assert!(matches!(open(b""), Err(BookError::Empty)));
        assert!(matches!(open(b" \t\n "), Err(BookError::Empty)));
        assert!(matches!(open(b"\0\0raw"), Err(BookError::Binary)));
        assert!(matches!(open(b"abc\0def\0"), Err(BookError::Binary)));
        assert!(matches!(
            open("开头\0正文\n".as_bytes()),
            Err(BookError::Binary)
        ));
        assert!(matches!(chapters("abc", "("), Err(BookError::Rule(_))));
        assert_eq!(chapters("短篇", "").unwrap()[0].offset, 0);
    }

    #[test]
    fn custom_rules_find_all_matches_across_lines_at_utf8_boundaries() {
        let text = "前言🌊 卷1 正文 卷2 正文";
        let found = chapters(text, r"卷[0-9]+").unwrap();
        assert_eq!(found.len(), 3);
        assert_eq!(found[0].title, "[前言]");
        for (chapter, title) in found[1..].iter().zip(["卷1", "卷2"]) {
            assert_eq!(chapter.title, title);
            assert_eq!(chapter.offset, text.find(title).unwrap());
        }
        let text = "卷一\n开端\n正文\n卷二\n结尾\n后记";
        assert_eq!(titles(text, r"^卷.\n.+$"), ["卷一\n开端", "卷二\n结尾"]);
        assert_eq!(titles(text, r"(?<=卷).(?=\n)"), ["[前言]", "一", "二"]);
        assert_eq!(
            titles("卷一 开篇\n卷二 尾声\n", r"^卷.(?= )"),
            ["卷一", "卷二"]
        );
        assert_eq!(titles(text, r"(?=卷)"), ["[全文]"]);
        assert_eq!(titles(text, r"^(?'kind'卷)(?<name>.)$"), ["卷一", "卷二"]);
    }

    #[test]
    fn chapter_rules_follow_qt_character_classes_and_unicode_opt_in() {
        let text = "卷1\n卷２\n卷三\n卷A";
        assert_eq!(titles(text, r"^卷\d$"), ["卷1"]);
        assert_eq!(
            titles(text, r"^(?=卷)卷[\D]$"),
            ["[前言]", "卷２", "卷三", "卷A"]
        );
        assert_eq!(titles(text, r"^卷\w$"), ["卷1", "卷A"]);
        assert_eq!(titles(text, r"^卷\W$"), ["[前言]", "卷２", "卷三"]);
        assert_eq!(titles(text, r"(*UCP)^卷\d$"), ["卷1", "卷２"]);
        assert_eq!(titles("卷A章", r"\bA\b"), ["[前言]", "A"]);
        assert_eq!(titles("卷A章", r"\bA(?=章)"), ["[前言]", "A"]);
        assert_eq!(titles("卷A章", r"\BA\B"), ["[全文]"]);
    }

    #[test]
    fn chapter_rules_distinguish_horizontal_vertical_and_ascii_spaces() {
        let text = "卷1 章\n卷2　章\n卷3\t章\n卷4\n章\n卷5f章";
        assert_eq!(titles(text, r"^卷.\h章$"), ["卷1 章", "卷2　章", "卷3\t章"]);
        assert_eq!(titles(text, r"^卷.\H章$"), ["[前言]", "卷4\n章", "卷5f章"]);
        assert_eq!(titles(text, r"^卷.\s章$"), ["卷1 章", "卷3\t章", "卷4\n章"]);
        assert_eq!(titles(text, r"^卷.\S章$"), ["[前言]", "卷2　章", "卷5f章"]);
        let text = "卷一\n标题\n卷二\u{2028}标题\n卷三\u{b}标题";
        for rule in [r"^卷.\v标题$", r"^卷.\R标题$"] {
            assert_eq!(
                titles(text, rule),
                ["卷一\n标题", "卷二\u{2028}标题", "卷三\u{b}标题"]
            );
        }
        assert_eq!(titles(text, r"^卷.\V标题$"), ["[全文]"]);
        assert_eq!(titles("卷一\n\n", r"卷.\Z"), ["[全文]"]);
        assert_eq!(titles("卷一\n", r"卷.\Z"), ["卷一"]);
    }

    #[test]
    fn chapter_classes_preserve_bracket_markers_and_literal_operators() {
        let text = "[卷一]\n【卷二】\n卷三\n";
        for rule in [r"^[【[]卷.[]】]$", r"^(?=.)[[【]卷.[]】]$"] {
            assert_eq!(titles(text, rule), ["[卷一]", "【卷二】"]);
        }
        assert_eq!(titles(text, r"^[[]卷.[]]$"), ["[卷一]"]);
        assert_eq!(
            titles("卷一\n卷二\n卷&", r"^卷[一&&二]$"),
            ["卷一", "卷二", "卷&"]
        );
        assert_eq!(titles("卷1\n卷三", r"^卷[[:digit:]三]$"), ["卷1", "卷三"]);
    }

    #[test]
    fn possessive_chapter_quantifiers_do_not_give_back_characters() {
        let text = "卷1\n卷12\n卷123";
        for rule in [r"^卷\d++\d$", r"^卷\d*+\d$", r"^卷\d{1,}+\d$"] {
            assert_eq!(titles(text, rule), ["[全文]"]);
        }
        assert_eq!(titles(text, r"^卷\d?+\d$"), ["[前言]", "卷12"]);
        assert_eq!(titles(text, r"^卷\d{1,2}+\d$"), ["[前言]", "卷123"]);
        assert_eq!(titles(text, r"^卷\d+?\d$"), ["[前言]", "卷12", "卷123"]);
        assert!(matches!(
            chapters(text, r"^卷\d**$"),
            Err(BookError::Rule(_))
        ));
    }

    #[test]
    fn extended_chapter_rules_retain_class_spaces_and_full_width_padding() {
        let text = "第 章\n第一章\n第　章\n第二章";
        assert_eq!(
            titles(text, r"(?x)^ 第 [ 一 二 ] 章 $"),
            ["第 章", "第一章", "第二章"]
        );
        assert_eq!(titles(text, r"(?x)^第　?章$"), ["[前言]", "第　章"]);
    }

    #[test]
    fn chapter_unicode_properties_distinguish_words_numbers_and_spaces() {
        let text = "卷一\n卷２\n卷_\n卷　号";
        assert_eq!(titles(text, r"^卷\p{Xwd}$"), ["卷一", "卷２", "卷_"]);
        assert_eq!(titles(text, r"^卷\p{Xan}$"), ["卷一", "卷２"]);
        assert_eq!(titles(text, r"^卷\P{Xwd}号$"), ["[前言]", "卷　号"]);
        assert_eq!(titles(text, r"^卷\p{Xsp}号$"), ["[前言]", "卷　号"]);
        assert_eq!(titles(text, r"(*UCP)^卷[[:alpha:]]$"), ["卷一"]);
    }

    #[test]
    fn chapter_comments_do_not_change_properties_or_group_options() {
        let text = "卷一章\n卷A章\n卷a章\n卷#章";
        for rule in [
            r"(?x)^卷\p{Han}章$ # \p{IsHan}",
            r"^卷(?#\u4E00)\p{Han}章$",
            "(?x)^卷(?i: # ) \\x{g}\n一)章$",
        ] {
            assert_eq!(titles(text, rule), ["卷一章"], "{rule}");
        }
        for rule in [
            r"(?x)^卷[#]章$",
            r"(?x)^卷\#章$",
            r"(?x)^卷(?-x:#)章$",
            r"(?x)^卷\Q#\E章$",
        ] {
            assert_eq!(titles(text, rule), ["[前言]", "卷#章"], "{rule}");
        }
        assert_eq!(
            titles(text, "(?i)^卷(?x:# (?-i)\na)章$"),
            ["[前言]", "卷A章", "卷a章"]
        );
        assert!(matches!(
            chapters(text, "卷(?#未结束"),
            Err(BookError::Rule(_))
        ));
    }

    #[test]
    fn chapter_comments_separate_backreferences_and_preserve_quantifier_limits() {
        for (mode, gap) in [("", "(?#注释)"), ("(?x)", "# 注释\n"), ("(?x)", " ")] {
            let rule = format!(r"{mode}^卷(一)\1{gap}0章$");
            assert_eq!(titles("卷一一0章", &rule), ["卷一一0章"]);
            let rule = format!(r"{mode}^卷a*{gap}+a章$");
            assert_eq!(titles("卷aa章", &rule), ["[全文]"]);
            for suffix in ["*", "{2}"] {
                let rule = format!("{mode}^卷a*{gap}{suffix}章$");
                assert!(
                    matches!(chapters("卷a章", &rule), Err(BookError::Rule(_))),
                    "{rule}"
                );
            }
        }
    }

    #[test]
    fn chapter_rules_accept_repeated_lookarounds_but_not_repeated_anchors() {
        let text = "卷一章\n卷A章";
        for anchor in [r"^", r"$", r"\A", r"\z", r"\Z", r"\b", r"\B"] {
            for repeat in ["?", "(?#注释)*", " +", "{1,2}"] {
                let rule = format!("(?x){anchor}{repeat}卷");
                assert!(
                    matches!(chapters(text, &rule), Err(BookError::Rule(_))),
                    "{rule}"
                );
            }
        }
        for rule in [
            r"(?=(卷))+\1一章",
            r"卷(?<=卷){2}一章",
            r"(?!卷)?卷一章",
            r"卷(?<!卷)*一章",
        ] {
            assert_eq!(titles(text, rule), ["卷一章"], "{rule}");
        }
        assert_eq!(titles(text, r"(?!卷)+卷一章"), ["[全文]"]);
    }

    #[test]
    fn chapter_rules_require_qt_property_names() {
        for rule in [
            r"\p{IsHan}",
            r"\p{han}",
            r"[\P{sc:Han}]",
            r"(?=卷)卷\p{Script=Han}",
            r"\p{scx:Han}",
            r"\p{IsGreek}",
            r"\p{Letter}",
            r"\p{Hani}",
            r"\pl",
        ] {
            assert!(
                matches!(chapters("卷一", rule), Err(BookError::Rule(_))),
                "{rule}"
            );
        }
        let text = "卷一\n卷A\n卷Σ\n卷。";
        assert_eq!(titles(text, r"^卷\p{Han}$"), ["卷一"]);
        assert_eq!(titles(text, r"^卷\p{Greek}$"), ["[前言]", "卷Σ"]);
        assert_eq!(titles(text, r"^卷\pL$"), ["卷一", "卷A", "卷Σ"]);
        assert_eq!(titles(r"\p{IsHan}", r"\Q\p{IsHan}\E"), [r"\p{IsHan}"]);
    }

    #[test]
    fn reopening_a_book_keeps_older_rust_property_aliases() {
        let file = NamedTempFile::new().unwrap();
        std::fs::write(file.path(), "卷一\n卷A\n卷二").unwrap();
        for rule in [r"^卷\p{IsHan}$", r"^卷\p{sc:Han}$", r"^卷\p{han}$"] {
            let book = Book::open(file.path(), rule, None).unwrap();
            let titles: Vec<_> = book.chapters.iter().map(Chapter::label).collect();
            assert_eq!(titles, ["卷一", "卷二"]);
        }
    }

    #[test]
    fn negated_chapter_properties_also_work_inside_character_classes() {
        let text = "卷一\n卷A\n卷。\n卷\u{e000}";
        assert_eq!(
            titles(text, r"^卷\p{^Xan}$"),
            ["[前言]", "卷。", "卷\u{e000}"]
        );
        assert_eq!(titles(text, r"^卷[\P{^Xwd}]$"), ["卷一", "卷A"]);
        assert_eq!(titles(text, r"^卷\p{Unknown}$"), ["[前言]", "卷\u{e000}"]);
    }

    #[test]
    fn chapter_unicode_spaces_include_horizontal_separators() {
        let text = "卷　章\n卷\u{180e}章\n卷\t章\n卷A章";
        for rule in [
            r"(*UCP)^卷[[:blank:]]章$",
            r"(*UCP)^卷[[:space:]]章$",
            r"(*UCP)^卷\s章$",
            r"^卷\p{Xsp}章$",
            r"^卷\h章$",
        ] {
            assert_eq!(
                titles(text, rule),
                ["卷　章", "卷\u{180e}章", "卷\t章"],
                "{rule}"
            );
        }
        assert_eq!(titles(text, r"^卷[[:blank:]]章$"), ["[前言]", "卷\t章"]);
        assert_eq!(titles(text, r"(*UCP)^卷\S章$"), ["[前言]", "卷A章"]);
    }

    #[test]
    fn chapter_case_options_fold_literals_but_preserve_unicode_categories() {
        let text = "卷A章\n卷a章\n卷Σ章\n卷σ章";
        for rule in [
            r"(*UCP)(?i)^卷[[:upper:]]章$",
            r"(?i)^卷\p{Lu}章$",
            r"(?i)^卷[^\p{Ll}]章$",
        ] {
            assert_eq!(titles(text, rule), ["卷A章", "卷Σ章"], "{rule}");
        }
        for rule in [r"(*UCP)(?i)^卷[[:lower:]a]章$", r"(?i)^卷[\p{Ll}a]章$"] {
            assert_eq!(titles(text, rule), ["卷A章", "卷a章", "卷σ章"], "{rule}");
        }
        assert_eq!(
            titles(text, r"(*UCP)(?i)^卷[^[:upper:]a]章$"),
            ["[前言]", "卷σ章"]
        );
    }

    #[test]
    fn chapter_rules_use_qt_escapes_and_ascii_word_folding() {
        assert_eq!(titles("第K章\n第K章", r"(?i)^第\w章$"), ["第K章"]);
        assert_eq!(titles("第一章", r"^第\x{4e00}章$"), ["第一章"]);
        assert_eq!(titles("卷1{,2}\n卷12", r"^卷\d{,2}$"), ["卷1{,2}"]);
        for rule in [r"^第\u4E00章$", r"^卷\d$+", r"^*"] {
            assert!(matches!(chapters("第一章", rule), Err(BookError::Rule(_))));
        }
    }

    #[test]
    fn class_ranges_require_single_character_endpoints() {
        let text = "卷A\n卷K\n卷-\n卷一";
        for mode in ["", "(?i)", "(*UCP)"] {
            for class in [
                r"[\w-Z]",
                r"[A-\d]",
                r"[A\w-Z]",
                r"[\d-\w]",
                r"[[:word:]-Z]",
                r"[A-[:word:]]",
                r"[[:bogus:]]",
                r"[[:^bogus:]]",
            ] {
                let rule = format!("{mode}^卷{class}$");
                assert!(
                    matches!(chapters(text, &rule), Err(BookError::Rule(_))),
                    "{rule}"
                );
            }
            for class in [r"[-A-K]", r"[A-K-]", r"[A-K--]", r"[\x41-\x4b\-]"] {
                let rule = format!("{mode}^卷{class}$");
                assert_eq!(titles(text, &rule), ["卷A", "卷K", "卷-"], "{rule}");
            }
        }
        for rule in [r"(?i)^卷[\w\-A]$", r"(?i)^卷[\w-]$", r"(?i)^卷[A-Z-\w]$"] {
            assert_eq!(titles(text, rule), ["卷A", "卷K", "卷-"], "{rule}");
        }
    }

    #[test]
    fn case_insensitive_ascii_classes_do_not_fold_unicode_literals() {
        let text = "卷K章\n卷k章\n卷K章\n卷ſ章\n卷一章";
        for rule in [
            r"(?i)^卷[\w]章$",
            r"(?i)^卷[[:word:]]章$",
            r"(?i)^卷[^\W]章$",
            r"(?i)^卷.\b(?=章)章$",
            r"^卷(?i:[[:lower:]])章$",
            r"^卷(?i:[[:upper:]]+)(?=章)章$",
        ] {
            assert_eq!(titles(text, rule), ["卷K章", "卷k章"], "{rule}");
        }
        assert_eq!(
            titles(text, r"(?i)^卷[\w一]章$"),
            ["卷K章", "卷k章", "卷一章"]
        );
        for rule in [r"(?i)^卷[^\w一]章$", r"(?i)^卷[^[:alpha:]一]章$"] {
            assert_eq!(titles(text, rule), ["[前言]", "卷K章", "卷ſ章"]);
        }
        assert_eq!(
            titles(text, r"(?i)^卷[\wK]章$"),
            ["卷K章", "卷k章", "卷K章"]
        );
        assert_eq!(
            titles(text, r"(?i)^卷[A-Z]章$"),
            ["卷K章", "卷k章", "卷K章", "卷ſ章"]
        );
        let text = "卷kKk章\n卷KKk章\n卷kkk章\n卷kKK章\n卷KKk章";
        assert_eq!(
            titles(text, r"^卷(?i:[[:upper:]](?-i:[[:upper:]]))[[:lower:]]章$"),
            ["卷kKk章", "卷KKk章"]
        );
    }

    #[test]
    fn chapter_repetitions_obey_qt_bounds_and_suffixes() {
        let text = "卷1章\n卷12章\n卷1{1, 2}章";
        for rule in [
            r"\d{1,0}",
            r"\d{1,65536}",
            r"\d???",
            r"\d{1,2}?+",
            r"\d+{1}",
        ] {
            assert!(
                matches!(chapters(text, rule), Err(BookError::Rule(_))),
                "{rule}"
            );
        }
        assert_eq!(titles(text, r"^卷\d{1, 2}章$"), ["[前言]", "卷1{1, 2}章"]);
        assert_eq!(titles("卷++章", r"^卷\+{2}章$"), ["卷++章"]);
        assert_eq!(titles("卷𐀀章", r"^卷\x{10000}章$"), ["卷𐀀章"]);
    }

    #[test]
    fn chapter_rules_accept_qt_character_codes_and_reject_invalid_scalars() {
        let text = "卷\t章\n卷一章\n卷A章";
        for rule in [r"^卷\x9章$", r"^卷\011章$", r"^卷[\o{11}]章$", r"^卷\cI章$"] {
            assert_eq!(titles(text, rule), ["卷\t章"]);
        }
        assert_eq!(titles(text, r"^卷\N{U+4e00}章$"), ["[前言]", "卷一章"]);
        assert_eq!(titles(text, r"^卷\N{1}章$"), ["卷\t章", "卷一章", "卷A章"]);
        for rule in [r"\N{U+110000}", r"\N{U+}", r"\o{8}", r"\o{154000}", r"\c一"] {
            assert!(
                matches!(chapters(text, rule), Err(BookError::Rule(_))),
                "{rule}"
            );
        }
    }

    #[test]
    fn unicode_word_classes_and_boundaries_use_the_same_qt_definition() {
        let text = "卷一章\n卷②章\n卷_章\n卷\u{301}章\n卷\u{203f}章";
        for rule in [r"(*UCP)^卷\w章$", r"(*UCP)^卷[\w]章$", r"(*UCP)^卷\B.章$"] {
            assert_eq!(titles(text, rule), ["卷一章", "卷②章", "卷_章"]);
        }
        for rule in [r"(*UCP)^卷\W章$", r"(*UCP)^卷\b.章$"] {
            assert_eq!(
                titles(text, rule),
                ["[前言]", "卷\u{301}章", "卷\u{203f}章"]
            );
        }
        let text = "卷。章\n卷é章\n卷一章\n卷\u{90}章";
        assert_eq!(titles(text, r"(*UCP)^卷[[:punct:]]章$"), ["卷。章"]);
        assert_eq!(
            titles(text, r"(*UCP)^卷[[:cntrl:]]章$"),
            ["[前言]", "卷\u{90}章"]
        );
        assert_eq!(titles(text, r"^卷\p{L&}章$"), ["[前言]", "卷é章"]);
    }

    #[test]
    fn chapter_graphemes_do_not_split_combining_or_joined_characters() {
        let text = "卷e\u{301}\n卷👩‍🚀\n卷🇨🇳\n卷甲乙\n卷각";
        assert_eq!(
            titles(text, r"^卷\X$"),
            ["卷e\u{301}", "卷👩‍🚀", "卷🇨🇳", "卷각"]
        );
        assert_eq!(titles("卷一", r"\X"), ["卷", "一"]);
        assert_eq!(titles("e\u{301}", r"\X\p{M}"), ["[全文]"]);
    }

    #[test]
    fn quoted_chapter_markers_and_escaped_backslashes_stay_literal() {
        let text = "第[1]+章\n第1章\n卷\\h";
        assert_eq!(titles(text, r"^\Q第[1]+\E章$"), ["第[1]+章"]);
        assert_eq!(titles(text, r"^\Q第[1]+章"), ["第[1]+章"]);
        assert_eq!(titles(text, r"^卷\\h$"), ["[前言]", r"卷\h"]);
        assert_eq!(titles(text, r"^\Q卷\h\E$"), ["[前言]", r"卷\h"]);
        assert!(matches!(chapters(text, r"[\h"), Err(BookError::Rule(_))));
        assert!(matches!(chapters(text, r"^卷\"), Err(BookError::Rule(_))));
    }

    #[test]
    fn empty_alternatives_do_not_hide_nonempty_headings_at_the_same_offset() {
        let text = "卷一\n卷二";
        for rule in [r"^|卷.", r"^(?=卷)|卷."] {
            assert_eq!(titles(text, rule), ["卷一", "卷二"]);
        }
        let text = "正文甲乙丙丁。\n".repeat(90_000) + "卷首\n";
        assert_eq!(titles(&text, r"^|卷."), ["[前言]", "卷首"]);
    }

    #[test]
    fn rejects_excessive_backtracking_without_returning_partial_results() {
        let text = format!("卷一\n{}", "x".repeat(32));
        assert!(matches!(
            chapters(&text, r"^卷.|^((x|xx)+)\1y$"),
            Err(BookError::Rule(_))
        ));
    }

    #[test]
    fn nearby_duplicates_use_title_tokens_and_utf16_distance() {
        let text = "卷 一\n卷   一\n第一章 风\n第一章 雪\n第二章 云";
        assert_eq!(titles(text, r"^.+$"), ["卷 一", "第一章 风", "第二章 云"]);
        for (distance, expected) in [(49, 1), (50, 2)] {
            let text = format!("卷一{}{}卷一", "🌊".repeat(23), " ".repeat(distance - 48));
            assert_eq!(titles(&text, "卷一").len(), expected);
        }
    }

    #[test]
    fn automatic_headings_keep_special_titles_and_numbered_prefixes() {
        for title in [
            "序章",
            "楔子",
            "引子",
            "尾声",
            "终章",
            "后记",
            "番外篇２：重逢",
            "第十二回 归来",
            "卷一·第２章 夜航",
            "序章 第一次相见",
        ] {
            let text = format!("　{title}\n第一句话说完，又回过头来。");
            assert_eq!(titles(&text, ""), [title]);
        }
        assert_eq!(titles("第一次回家\n章回小说\n去看看序章", ""), ["[全文]"]);
    }

    #[test]
    fn large_chapter_numbers_keep_their_place_in_the_sequence() {
        assert_eq!(
            titles("第1章 甲\n正文第50章 乙\n第999999999章 丙", ""),
            ["第1章 甲", "第50章 乙", "第999999999章 丙"]
        );
        assert_eq!(
            titles("第万章 甲\n正文第1章 乙\n第3章 丙", ""),
            ["第万章 甲", "第1章 乙", "第3章 丙"]
        );
    }

    #[test]
    fn recovers_longest_sequence_in_each_numbered_gap() {
        let text = "第1章 甲\n见第7章\n见第1章。正文第2章 乙\n正文第3章 丙\n第8章 丁\n见第19章\n正文第9章 戊\n正文第10章 己\n";
        assert_eq!(
            titles(text, ""),
            [
                "第1章 甲",
                "第2章 乙",
                "第3章 丙",
                "第8章 丁",
                "第9章 戊",
                "第10章 己"
            ]
        );
    }

    fn titles(text: &str, rule: &str) -> Vec<String> {
        chapters(text, rule)
            .unwrap()
            .into_iter()
            .map(|c| c.title)
            .collect()
    }

    #[test]
    fn limits_oversized_input_and_dense_custom_matches() {
        let file = NamedTempFile::new().unwrap();
        file.as_file().set_len(MAX_BYTES + 1).unwrap();
        assert!(matches!(
            Book::open(file.path(), "", None),
            Err(BookError::TooLarge)
        ));
        let lines = "x\n".repeat(MAX_CHAPTERS + 1);
        assert!(matches!(
            chapters(&lines, "x"),
            Err(BookError::TooManyChapters)
        ));
    }

    #[test]
    fn heading_style_uses_the_first_trimmed_paragraph_in_utf16_units() {
        for (suffix, styled) in [("", true), ("尾", false)] {
            let text = format!("\n　卷一{}{suffix}　\n正文\n", "🌊".repeat(29));
            let chapters = chapters(&text, "^　卷一").unwrap();
            let first = &chapters[0];
            assert_eq!(first.title, "卷一");
            assert_eq!(first.is_heading_at(&text, 0), styled);
            assert_eq!(first.is_heading_at(&text, text.find('卷').unwrap()), styled);
            assert!(!first.is_heading_at(&text, text.find("正文").unwrap()));
        }
        let text = format!("卷一卷二{}", "字".repeat(60));
        let chapters = chapters(&text, "卷.").unwrap();
        assert!(chapters[0].is_heading_at(&text, 0));
        assert!(!chapters[1].is_heading_at(&text, chapters[1].offset));
    }

    #[test]
    fn explicit_titles_can_share_the_labels_of_synthetic_chapters() {
        let text = "[前言]\n作者有话说\n[全文]\n故事开始";
        let actual = chapters(text, r"^\[.+\]").unwrap();
        assert_eq!(actual.len(), 2);
        for chapter in actual {
            assert!(chapter.is_heading_at(text, chapter.offset));
        }
        assert!(!chapters(text, "").unwrap()[0].is_heading_at(text, 0));
    }

    #[test]
    fn distinguishes_headings_from_prose() {
        let text = "　\n楔子\n正文\n第一回 桃园\n第一回合输了\n第一卷第三章 雪\n第三章 雪\n他翻到第四章的时候。\n番外二 婚后\n";
        assert_eq!(
            titles(text, ""),
            ["楔子", "第一回 桃园", "第一卷第三章 雪", "番外二 婚后"]
        );
        assert_eq!(
            titles("Chapter 42\n第1章 甲\nChapter 43\n", r"^Chapter \d+"),
            ["Chapter 42", "Chapter 43"]
        );
    }

    #[test]
    fn recovers_missing_line_breaks_between_numbered_chapters() {
        let text =
            "第九十九章 雨\n正文第一百章 风\n正文第一百零一章 雪\n第一百一十一章 云\n请看第900章\n";
        assert_eq!(
            titles(text, ""),
            [
                "第九十九章 雨",
                "第一百章 风",
                "第一百零一章 雪",
                "第一百一十一章 云"
            ]
        );
    }

    #[test]
    fn skips_table_of_contents() {
        let body = "夜色渐深。".repeat(50);
        let text = format!("目录\n第1章 风\n第2章 雪\n第1章 风\n{body}\n第2章 雪\n{body}");
        assert_eq!(titles(&text, ""), ["[前言]", "第1章 风", "第2章 雪"]);
        assert_eq!(
            chapters(&text, "").unwrap()[1].offset,
            text.rfind("第1章").unwrap()
        );
    }

    #[test]
    fn short_chapters_use_the_capped_average_in_utf16_units() {
        let titles_for = |first: usize, second: &str| {
            let text = format!("第1章\n{}\n第2章\n{second}\n第3章\n尾", "甲".repeat(first));
            titles(&text, "")
        };
        let short = "🌊　".repeat(99) + "乙";
        assert_eq!(titles_for(2199, &short), ["第1章", "第2章", "第3章"]);
        assert_eq!(titles_for(2200, &short), ["第1章", "第3章"]);
        assert_eq!(titles_for(8000, &short), ["第1章", "第3章"]);
        assert_eq!(
            titles_for(8000, &(short + "丙")),
            ["第1章", "第2章", "第3章"]
        );
    }

    #[test]
    fn skips_author_notes_between_numbered_chapters() {
        let body = "夜色渐深。".repeat(50);
        let text = format!(
            "第10章 风\n{body}\n第11章 雪\n{body}\n第12章 雨\n第三章完毕。\n{body}\n第13章 云\n{body}"
        );
        assert_eq!(
            titles(&text, ""),
            ["第10章 风", "第11章 雪", "第12章 雨", "第13章 云"]
        );
    }

    #[test]
    fn opening_utf32_with_bom_preserves_character_boundaries() {
        let bytes: Vec<_> = "\u{feff}😀正文"
            .chars()
            .flat_map(|c| u32::from(c).to_le_bytes())
            .collect();
        assert_eq!(open(&bytes).unwrap().text, "😀正文");
    }
}
