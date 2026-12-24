//! Spanish if Windows is in Spanish, otherwise English.

use std::sync::OnceLock;

#[link(name = "kernel32")]
unsafe extern "system" {
    fn GetUserDefaultUILanguage() -> u16;
}

pub fn es() -> bool {
    static ES: OnceLock<bool> = OnceLock::new();
    // `--english` / `--spanish`: to see it in the other language.
    *ES.get_or_init(|| {
        if std::env::args().any(|a| a == "--english") {
            return false;
        }
        // SAFETY: takes no parameters; the primary language is the low 10 bits (0x0A: Spanish).
        std::env::args().any(|a| a == "--spanish")
            || unsafe { GetUserDefaultUILanguage() } & 0x3ff == 0x0a
    })
}

/// The text in the launcher's language.
pub fn t<'a>(espanol: &'a str, ingles: &'a str) -> &'a str {
    if es() {
        espanol
    } else {
        ingles
    }
}
