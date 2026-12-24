//! PureDark's add-on, downloaded from its author's page when the player asks for it.
//! We do not distribute it: it comes from their GitHub and is installed only if its hash is the expected one.

use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;

use sha2::{Digest, Sha256};

use crate::estado::PUREDARK;
use crate::sistema::SIN_VENTANA;

const DIRECCION: &str = "https://github.com/PureDark/UEVR/releases/download/UEVR_AFW_v1.0-beta.6/UEVR-nightly_AFW_v1.0-beta.6.zip";
const HUELLA_ZIP: &str = "c5eb5d3f6c356d20d817849c0cf5cc95356ed03aa99100b6237dbb3081dbbe2c";
/// The same one `vivr_host` requires (`cpp/pd.cpp`).
const HUELLA_DLL: &str = "5f3cfc38903ac438241a3c47cb4bc3ac329cb39b056e33a63c20045fe15336f9";

#[derive(Debug, PartialEq, Eq)]
pub enum Fallo {
    /// Could not download it (no internet, page down...).
    Red,
    /// The download is not the expected file: not installed.
    Distinto,
    /// Could not open the zip or write to the folder.
    Disco,
}

fn huella(datos: &[u8]) -> String {
    Sha256::digest(datos)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

/// `curl` and `tar` come with Windows 10 and 11: by full path, not the first one found.
fn de_windows(programa: &str) -> Command {
    let raiz =
        std::env::var_os("SystemRoot").map_or_else(|| PathBuf::from(r"C:\Windows"), PathBuf::from);
    let mut c = Command::new(raiz.join("System32").join(programa));
    c.creation_flags(SIN_VENTANA);
    c
}

/// Reads the zip and leaves the add-on in `mods`, only if both hashes are the expected ones.
fn instalar(zip: &Path, mods: &Path, huella_zip: &str, huella_dll: &str) -> Result<(), Fallo> {
    let datos = std::fs::read(zip).map_err(|_| Fallo::Disco)?;
    if huella(&datos) != huella_zip {
        return Err(Fallo::Distinto);
    }
    let o = de_windows("tar.exe")
        .arg("-xOf")
        .arg(zip)
        .arg(PUREDARK)
        .output()
        .map_err(|_| Fallo::Disco)?;
    if !o.status.success() {
        return Err(Fallo::Disco);
    }
    if huella(&o.stdout) != huella_dll {
        return Err(Fallo::Distinto);
    }
    // Under another name first: the mod never sees half a file.
    let nuevo = mods.join("PDAFWPlugin.nuevo");
    std::fs::write(&nuevo, &o.stdout)
        .and_then(|()| std::fs::rename(&nuevo, mods.join(PUREDARK)))
        .map_err(|_| Fallo::Disco)
}

/// Downloads and installs the add-on (about 9 MB). Slow: keep it off the window's thread.
pub fn puredark(mods: &Path) -> Result<(), Fallo> {
    let zip = std::env::temp_dir().join(format!("gta6-vr-puredark-{}.zip", std::process::id()));
    let bajado = de_windows("curl.exe")
        .args([
            "--fail",
            "--silent",
            "--location",
            "--proto",
            "=https",
            "--connect-timeout",
            "20",
            "--max-time",
            "600",
            "--max-filesize",
            "50000000",
            "--output",
        ])
        .arg(&zip)
        .arg(DIRECCION)
        .status();
    let r = match bajado {
        Ok(s) if s.success() => instalar(&zip, mods, HUELLA_ZIP, HUELLA_DLL),
        _ => Err(Fallo::Red),
    };
    let _ = std::fs::remove_file(zip);
    r
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The real download, from GitHub (`cargo test -- --ignored`).
    #[test]
    #[ignore = "downloads 9 MB"]
    fn puredark_de_verdad() {
        let d = std::env::temp_dir().join(format!("gta6vr-real-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        assert_eq!(puredark(&d), Ok(()));
        assert_eq!(
            huella(&std::fs::read(d.join(PUREDARK)).unwrap()),
            HUELLA_DLL
        );
        std::fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn solo_se_instala_lo_esperado() {
        let d = std::env::temp_dir().join(format!("gta6vr-bajar-{}", std::process::id()));
        std::fs::create_dir_all(d.join("mods")).unwrap();
        std::fs::write(d.join(PUREDARK), b"complemento").unwrap();
        std::fs::write(d.join("otro.txt"), b"otro").unwrap();
        let zip = d.join("p.zip");
        let s = de_windows("tar.exe")
            .args(["-a", "-cf"])
            .arg(&zip)
            .arg("-C")
            .arg(&d)
            .args(["otro.txt", PUREDARK])
            .status()
            .unwrap();
        assert!(s.success());
        let (mods, hz, hd) = (
            d.join("mods"),
            huella(&std::fs::read(&zip).unwrap()),
            huella(b"complemento"),
        );
        assert_eq!(instalar(&zip, &mods, HUELLA_ZIP, &hd), Err(Fallo::Distinto));
        assert_eq!(instalar(&zip, &mods, &hz, HUELLA_DLL), Err(Fallo::Distinto));
        assert!(!mods.join(PUREDARK).exists());
        assert_eq!(instalar(&zip, &mods, &hz, &hd), Ok(()));
        assert_eq!(std::fs::read(mods.join(PUREDARK)).unwrap(), b"complemento");
        std::fs::remove_dir_all(&d).unwrap();
    }
}
