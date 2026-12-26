//! Repair display labels only. The original OS path remains the file and history key.
use encoding_rs::{GB18030, WINDOWS_1252};
use regex::Regex;
use std::{path::Path, sync::LazyLock};

// ZIP readers can interpret untagged filenames using these DOS code pages.
// Each row covers 32 consecutive bytes, starting at 0x80. ASCII is unchanged.
const CP437: &str = concat!(
    "ÇüéâäàåçêëèïîìÄÅÉæÆôöòûùÿÖÜ¢£¥₧ƒ",
    "áíóúñÑªº¿⌐¬½¼¡«»░▒▓│┤╡╢╖╕╣║╗╝╜╛┐",
    "└┴┬├─┼╞╟╚╔╩╦╠═╬╧╨╤╥╙╘╒╓╫╪┘┌█▄▌▐▀",
    "αßΓπΣσµτΦΘΩδ∞φε∩≡±≥≤⌠⌡÷≈°∙·√ⁿ²■\u{a0}",
);
const CP850: &str = concat!(
    "ÇüéâäàåçêëèïîìÄÅÉæÆôöòûùÿÖÜø£Ø×ƒ",
    "áíóúñÑªº¿®¬½¼¡«»░▒▓│┤ÁÂÀ©╣║╗╝¢¥┐",
    "└┴┬├─┼ãÃ╚╔╩╦╠═╬¤ðÐÊËÈıÍÎÏ┘┌█▄¦Ì▀",
    "ÓßÔÒõÕµþÞÚÛÙýÝ¯´\u{ad}±‗¾¶§÷¸°¨·¹³²■\u{a0}",
);

fn dos_bytes(name: &str, high: &str) -> Option<Vec<u8>> {
    name.chars()
        .map(|c| {
            if c.is_ascii() {
                Some(c as u8)
            } else {
                high.chars().position(|v| v == c).map(|i| 0x80 + i as u8)
            }
        })
        .collect()
}

fn western_bytes(name: &str) -> Option<Vec<u8>> {
    // Some extractors mix Latin-1 control bytes and CP1252 punctuation.
    name.chars()
        .map(|c| {
            if let Ok(byte) = u8::try_from(c) {
                return Some(byte);
            }
            let mut buf = [0; 4];
            let (bytes, _, failed) = WINDOWS_1252.encode(c.encode_utf8(&mut buf));
            (!failed).then(|| bytes[0])
        })
        .collect()
}

fn plausible(name: &str) -> bool {
    static HAN: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\p{Han}").unwrap());
    static TITLE: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"\A[\p{Han}\p{Common}A-Za-zＡ-Ｚａ-ｚ]+\z").unwrap());
    !name.chars().any(char::is_control) && HAN.is_match(name) && TITLE.is_match(name)
}

fn decode(bytes: &[u8], try_gb: bool) -> Option<String> {
    // Avoid interpreting adjacent accents in words such as "créée" as Chinese.
    if !bytes
        .windows(4)
        .any(|run| run.iter().all(|b| !b.is_ascii()))
    {
        return None;
    }
    if let Ok(text) = std::str::from_utf8(bytes)
        && plausible(text)
    {
        return Some(text.to_owned());
    }
    if try_gb {
        let text = GB18030.decode_without_bom_handling_and_without_replacement(bytes)?;
        return plausible(&text).then(|| text.into_owned());
    }
    None
}

fn repair(name: &str) -> Option<String> {
    if name.is_ascii() || name.contains(char::REPLACEMENT_CHARACTER) {
        return None;
    }
    if let Some(text) = western_bytes(name).and_then(|b| decode(&b, true)) {
        return Some(text);
    }
    for table in [CP437, CP850] {
        if let Some(text) = dos_bytes(name, table).and_then(|b| decode(&b, true)) {
            return Some(text);
        }
    }
    let (bytes, _, failed) = GB18030.encode(name);
    if failed {
        return None;
    }
    decode(&bytes, false)
}

pub fn display_name(path: &Path) -> String {
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    repair(&name).unwrap_or_else(|| name.into_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn repairs_chinese_titles_from_archives() {
        let title = "《儒道至圣》（校对版全本）作者：永恒之火.txt";
        for (original, misread) in [
            (title, "í╢╚σ╡└╓┴╩Ñí╖ú¿╨ú╢╘░µ╚½▒╛ú⌐╫≈╒▀ú║╙└║π╓«╗≡.txt"),
            (title, "íÂ╚ÕÁ└Í┴╩ÑíÀú¿ðúÂÈ░µ╚½▒¥ú®Î¸ı▀ú║Ë└║ÒÍ«╗\u{ad}.txt"),
            ("《三体》全集.txt", "πÇèΣ╕ëΣ╜ôπÇïσà¿Θ¢å.txt"),
            ("《三体》全集.txt", "ÒÇèõ©ëõ¢ôÒÇïÕà¿Úøå.txt"),
            ("《三体》全集.txt", "ã€Šä¸‰ä½“ã€‹å…¨é›†.txt"),
            ("儒道至圣.txt", "鍎掗亾鑷冲湥.txt"),
            ("三体 Vol.1 [全本].txt", "ÈýÌå Vol.1 [È«±¾].txt"),
        ] {
            assert_eq!(display_name(Path::new(misread)), original, "{misread}");
        }
        for original in [title, "朱镕基传.txt", "倚天屠龍記.txt"] {
            let (gb, _, _) = GB18030.encode(original);
            for bytes in [gb.as_ref(), original.as_bytes()] {
                let misread: String = bytes.iter().copied().map(char::from).collect();
                assert_eq!(display_name(Path::new(&misread)), original);
            }
        }
    }

    #[test]
    fn leaves_ordinary_and_damaged_names_unchanged() {
        for name in [
            "",
            "The Three-Body Problem.txt",
            "三体.第一部.txt",
            "倚天屠龍記.txt",
            "吾輩は猫である.txt",
            "소나기.txt",
            "Война и мир.txt",
            "Οδύσσεια.txt",
            "Alice’s “Adventures” – 1….txt",
            "Pokémon à Noël.txt",
            "La fille créée.txt",
            "ÈåµÀÿ.txt",
            "ÈåµÀÖ",
            "三体ÈåµÀ",
            "ÈåµÀ�.txt",
        ] {
            assert_eq!(display_name(Path::new(name)), name);
        }
    }
}
