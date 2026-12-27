use std::path::PathBuf;

/// 只读取 text/uri-list 的第一项，忽略注释，不跟随远程主机。
pub fn dropped_uri(text: &str) -> Option<PathBuf> {
    let uri = text
        .lines()
        .find(|line| !line.is_empty() && !line.starts_with('#'))?;
    let (scheme, location) = uri.split_once(':')?;
    if !scheme.eq_ignore_ascii_case("file") {
        return None;
    }
    let path = if let Some(authority) = location.strip_prefix("//") {
        let slash = authority.find('/')?;
        let (host, path) = authority.split_at(slash);
        if !host.is_empty() && !host.eq_ignore_ascii_case("localhost") {
            return None;
        }
        path
    } else {
        location
    };
    if !path.starts_with('/') || path.contains(['?', '#']) {
        return None;
    }
    let bytes: Vec<u8> = percent_encoding::percent_decode_str(path).collect();
    if bytes.contains(&0) || bytes.starts_with(b"//") {
        return None;
    }
    #[cfg(unix)]
    {
        use std::os::unix::ffi::OsStringExt;
        Some(std::ffi::OsString::from_vec(bytes).into())
    }
    #[cfg(not(unix))]
    {
        let path = String::from_utf8(bytes).ok()?;
        native_path(path.strip_prefix('/')?)
    }
}

#[cfg(any(not(unix), target_os = "macos"))]
pub fn native_path(text: &str) -> Option<PathBuf> {
    let path = PathBuf::from(text.lines().next()?);
    #[cfg(windows)]
    {
        use std::path::{Component, Prefix};
        let Component::Prefix(prefix) = path.components().next()? else {
            return None;
        };
        if !matches!(prefix.kind(), Prefix::Disk(_) | Prefix::VerbatimDisk(_)) {
            return None;
        }
    }
    path.is_absolute().then_some(path)
}

#[cfg(all(test, windows))]
#[test]
fn drive_paths_cannot_be_replaced_by_network_shares() {
    assert_eq!(dropped_uri("file:///C:/a.txt"), Some("C:/a.txt".into()));
    assert_eq!(native_path(r"C:\书.txt"), Some(r"C:\书.txt".into()));
    assert_eq!(native_path(r"\\server\share\book.txt"), None);
    assert_eq!(dropped_uri("file:///%5C%5Cserver%5Cshare%5Ca.txt"), None);
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    #[test]
    fn file_list_uses_only_the_first_local_path_and_decodes_once() {
        let text =
            "# 注释\r\nfile://localhost/tmp/%E4%B9%A6%20%23%2520.TXT\r\nfile:///tmp/b.txt\r\n";
        assert_eq!(dropped_uri(text), Some("/tmp/书 #%20.TXT".into()));
        assert_eq!(
            dropped_uri("file:/tmp/a+b.txt"),
            Some("/tmp/a+b.txt".into())
        );
        for uri in [
            "https://example.org/a.txt",
            "file://remote/a.txt",
            "file:book.txt",
            "file:///tmp/%00.txt",
            "file:////server/a.txt",
            "file:///tmp/a#b.txt",
        ] {
            assert_eq!(dropped_uri(&format!("{uri}\nfile:///b.txt")), None);
        }
    }
}
