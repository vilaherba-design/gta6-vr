//! Questions to Windows, without opening console windows.

use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;

pub const SIN_VENTANA: u32 = 0x0800_0000;

fn salida(programa: &str, args: &[&str]) -> Option<String> {
    let o = Command::new(programa)
        .args(args)
        .creation_flags(SIN_VENTANA)
        .output()
        .ok()?;
    o.status
        .success()
        .then(|| String::from_utf8_lossy(&o.stdout).into_owned())
}

/// The value in a line of `reg query` (name, type, value).
pub fn valor_reg(texto: &str) -> Option<String> {
    texto
        .lines()
        .find_map(|l| l.split_once("REG_SZ").map(|(_, v)| v.trim().to_string()))
        .filter(|v| !v.is_empty())
}

pub fn openxr_activo() -> Option<PathBuf> {
    salida(
        "reg",
        &[
            "query",
            r"HKLM\SOFTWARE\Khronos\OpenXR\1",
            "/v",
            "ActiveRuntime",
            "/reg:64",
        ],
    )
    .and_then(|t| valor_reg(&t))
    .map(PathBuf::from)
}

/// Whether a VODKA is already open (two at once would fight over the cache and the save).
pub fn vodka_abierto() -> bool {
    salida(
        "tasklist",
        &["/FI", "IMAGENAME eq vodka*", "/NH", "/FO", "CSV"],
    )
    .is_some_and(|t| hay_motor(&t))
}

/// Whether a list of `tasklist` in CSV has one of VODKA's programs (its launchers do not count).
fn hay_motor(lista: &str) -> bool {
    lista
        .lines()
        .filter_map(|l| l.trim_start().strip_prefix('"')?.split('"').next())
        .any(|n| {
            crate::estado::MOTORES
                .iter()
                .any(|m| m.eq_ignore_ascii_case(n))
        })
}

pub fn abrir(ruta: &Path) {
    let _ = Command::new("explorer").arg(ruta).spawn();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn el_lanzador_de_vodka_no_es_el_juego() {
        assert!(hay_motor("\"vodka.exe\",\"12\",\"Console\"\r\n"));
        assert!(hay_motor(
            "\r\n\"vodka-launcher.exe\",\"3\"\r\n\"Vodka-continued.exe\",\"12\"\r\n"
        ));
        assert!(!hay_motor(
            "\"vodka-launcher.exe\",\"3\"\r\n\"vodka-continued-launcher.exe\",\"4\"\r\n"
        ));
        assert!(!hay_motor(
            "INFO: No tasks are running which match the specified criteria.\r\n"
        ));
    }

    #[test]
    fn se_lee_el_registro() {
        let t = "\r\nHKEY_LOCAL_MACHINE\\SOFTWARE\\Khronos\\OpenXR\\1\r\n    ActiveRuntime    REG_SZ    C:\\Program Files\\VD\\a.json\r\n\r\n";
        assert_eq!(
            valor_reg(t).as_deref(),
            Some("C:\\Program Files\\VD\\a.json")
        );
        assert_eq!(valor_reg("ERROR"), None);
    }
}
