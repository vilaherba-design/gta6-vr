//! Finding the active OpenXR runtime's library without the Khronos loader: its manifest is a
//! small JSON file whose `runtime.library_path` names the DLL (absolute, or relative to the
//! manifest).

use std::path::{Path, PathBuf};

/// The string value of `key` (its first appearance as a key) in `json`.
pub(crate) fn string_value(json: &str, key: &str) -> Option<String> {
    let needle = format!("\"{key}\"");
    let mut from = 0;
    while let Some(at) = json[from..].find(&needle) {
        let after = from + at + needle.len();
        let rest = json[after..].trim_start();
        if let Some(rest) = rest.strip_prefix(':') {
            let rest = rest.trim_start();
            if let Some(rest) = rest.strip_prefix('"') {
                return unescape(rest);
            }
        }
        from = after;
    }
    None
}

/// The JSON string that starts (after its opening quote) at `s`.
fn unescape(s: &str) -> Option<String> {
    let mut out = String::new();
    let mut chars = s.chars();
    loop {
        match chars.next()? {
            '"' => return Some(out),
            '\\' => match chars.next()? {
                'n' => out.push('\n'),
                't' => out.push('\t'),
                'r' => out.push('\r'),
                'b' => out.push('\u{8}'),
                'f' => out.push('\u{c}'),
                'u' => {
                    let hex: String = chars.by_ref().take(4).collect();
                    let code = u32::from_str_radix(&hex, 16).ok()?;
                    out.push(char::from_u32(code).unwrap_or('\u{fffd}'));
                }
                c => out.push(c), // \\ \/ \"
            },
            c => out.push(c),
        }
    }
}

/// The runtime's library, from the text of its manifest at `manifest`.
pub(crate) fn library_of(manifest: &Path, json: &str) -> Option<PathBuf> {
    let lib = string_value(json.trim_start_matches('\u{feff}'), "library_path")?;
    if lib.is_empty() {
        return None;
    }
    let lib = lib.replace('/', "\\");
    let absolute = lib.starts_with("\\\\") || lib.as_bytes().get(1) == Some(&b':');
    if absolute {
        return Some(PathBuf::from(lib));
    }
    let dir = manifest.parent()?;
    let mut path = dir.to_path_buf();
    for part in lib.split('\\') {
        match part {
            "" | "." => {}
            ".." => {
                path.pop();
            }
            p => path.push(p),
        }
    }
    Some(path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn absolute_path_with_escapes() {
        let json = r#"{ "file_format_version": "1.0.0", "runtime": { "name": "VDXR", "library_path": "C:\\Program Files\\Virtual Desktop Streamer\\OpenXR\\virtualdesktop-openxr.dll" } }"#;
        let lib = library_of(Path::new("C:\\x\\m.json"), json).unwrap();
        assert_eq!(
            lib.to_string_lossy(),
            "C:\\Program Files\\Virtual Desktop Streamer\\OpenXR\\virtualdesktop-openxr.dll"
        );
        assert_eq!(string_value(json, "name").as_deref(), Some("VDXR"));
    }

    #[test]
    fn relative_path_is_beside_the_manifest() {
        let json =
            "\u{feff}{\"runtime\":{\"library_path\" : \".\\\\bin\\\\..\\\\vrclient_x64.dll\"}}";
        let lib = string_value(json.trim_start_matches('\u{feff}'), "library_path").unwrap();
        assert_eq!(lib, ".\\bin\\..\\vrclient_x64.dll");
    }

    #[test]
    fn forward_slashes_and_missing_key() {
        assert_eq!(
            string_value(r#"{"library_path":"C:/a/b.dll"}"#, "library_path").as_deref(),
            Some("C:/a/b.dll")
        );
        assert_eq!(string_value(r#"{"runtime":{}}"#, "library_path"), None);
        // The key's name inside a value is not the key.
        assert_eq!(
            string_value(
                r#"{"name":"library_path","library_path":"x.dll"}"#,
                "library_path"
            )
            .as_deref(),
            Some("x.dll")
        );
    }
}
