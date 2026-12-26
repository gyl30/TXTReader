mod index;
pub use index::chapters;

use std::{fs::File, io::Read, path::Path};

use chardetng::{EncodingDetector, Iso2022JpDetection, Utf8Detection};
use encoding_rs::{Encoding, GB18030, GBK, UTF_8};
use thiserror::Error;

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
    Rule(#[from] regex::Error),
    #[error("识别到的章节超过 {MAX_CHAPTERS} 个，请缩小规则的匹配范围")]
    TooManyChapters,
}

impl Book {
    pub fn open(
        path: &Path,
        rule: &str,
        encoding: Option<&'static Encoding>,
    ) -> Result<Self, BookError> {
        if !path.metadata()?.is_file() {
            return Err(BookError::Binary);
        }
        let file = File::open(path)?;
        let size = file.metadata()?.len();
        if size > MAX_BYTES {
            return Err(BookError::TooLarge);
        }
        let mut bytes = Vec::with_capacity(size as usize);
        file.take(MAX_BYTES + 1).read_to_end(&mut bytes)?;
        if bytes.len() as u64 > MAX_BYTES {
            return Err(BookError::TooLarge);
        }
        let (mut text, encoding) = match encoding {
            Some(enc) => (
                enc.decode_with_bom_removal(&bytes).0.into_owned(),
                enc.name(),
            ),
            None => decode(bytes),
        };
        if text.trim().is_empty() {
            return Err(BookError::Empty);
        }
        if text.contains('\0') {
            return Err(BookError::Binary);
        }
        if text.contains('\r') {
            text = text.replace("\r\n", "\n").replace('\r', "\n");
        }
        let chapters = chapters(&text, rule)?;
        Ok(Self {
            text,
            encoding,
            chapters,
        })
    }
}

fn decode(bytes: Vec<u8>) -> (String, &'static str) {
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
    if let Some((enc, _)) = Encoding::for_bom(&bytes) {
        return (enc.decode(&bytes).0.into_owned(), enc.name());
    }
    let bytes = match String::from_utf8(bytes) {
        Ok(text) => return (text, UTF_8.name()),
        Err(error) => error.into_bytes(),
    };
    let start = bytes.iter().position(|b| !b.is_ascii()).unwrap_or_default();
    let end = (start + 1024 * 1024).min(bytes.len());
    let mut detector = EncodingDetector::new(Iso2022JpDetection::Allow);
    detector.feed(&bytes[start..end], end == bytes.len());
    let guess = detector.guess(None, Utf8Detection::Allow);
    let enc = if guess == GBK { GB18030 } else { guess };
    (enc.decode(&bytes).0.into_owned(), enc.name())
}

#[cfg(test)]
mod tests {
    use super::*;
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
        assert!(matches!(open(b"\0\0raw"), Err(BookError::Binary)));
        assert!(matches!(chapters("abc", "("), Err(BookError::Rule(_))));
        assert_eq!(chapters("短篇", "").unwrap()[0].offset, 0);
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
