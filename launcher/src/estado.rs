//! What playing in VR needs, checked without changing anything.

use std::path::{Path, PathBuf};

use crate::config::Ajustes;
use crate::idioma::t;
use crate::sistema;

/// The programs that run the game, the preferred one first: whoever updates to vodka-continued keeps the old
/// `vodka.exe` in the same folder.
pub const MOTORES: [&str; 2] = ["vodka-continued.exe", "vodka.exe"];
pub const JUEGO: &str = "game_scarlett_master.exe";
/// What the mod needs in its folder.
pub const NECESARIOS: [&str; 2] = ["vivr.dll", "vivr_host.dll"];
/// Improves the HUD, but the game can be played without it.
pub const HUD: &str = "vivr_hud.dll";
/// PureDark's add-on, only for alternate eyes. Not ours: see `bajar.rs`.
pub const PUREDARK: &str = "PDAFWPlugin.dll";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Nivel {
    Bien,
    Aviso,
    Falta,
}

#[derive(Clone, Debug)]
pub struct Linea {
    /// For the program ("VODKA", "Juego"...); `nombre` is what people read.
    pub id: &'static str,
    pub nombre: &'static str,
    pub nivel: Nivel,
    pub texto: String,
}

/// The VODKA program in a folder, if there is one.
pub fn motor_en(carpeta: &Path) -> Option<PathBuf> {
    MOTORES
        .iter()
        .map(|m| carpeta.join(m))
        .find(|p| p.is_file())
}

/// VODKA's version, from the first entry of its CHANGELOG.
pub fn version_de(changelog: &str) -> Option<String> {
    changelog
        .lines()
        .find_map(|l| l.strip_prefix("## "))
        .and_then(|l| l.split_whitespace().next())
        .map(|v| {
            v.trim_start_matches(['v', '['])
                .trim_end_matches(']')
                .to_string()
        })
        .filter(|v| v.starts_with(|c: char| c.is_ascii_digit()))
}

pub fn motor(a: &Ajustes) -> Linea {
    let (id, nombre) = ("VODKA", "VODKA");
    let Some(programa) = motor_en(&a.vodka) else {
        return Linea {
            id,
            nombre,
            nivel: Nivel::Falta,
            texto: t(
                "No lo encuentro. Pulsa Cambiar y elige su carpeta.",
                "Not found. Press Change and pick its folder.",
            )
            .into(),
        };
    };
    let nombre = if programa.ends_with(MOTORES[0]) {
        "vodka-continued"
    } else {
        nombre
    };
    let v = std::fs::read_to_string(a.vodka.join("CHANGELOG.md"))
        .ok()
        .and_then(|t| version_de(&t));
    // SDL3.dll beside the program silences the headset controllers unless turned off (`jugar.rs` does).
    Linea {
        id,
        nombre,
        nivel: Nivel::Bien,
        texto: v.map_or_else(
            || t("Encontrado", "Found").into(),
            |v| format!("{} {v}", t("Versión", "Version")),
        ),
    }
}

pub fn juego(a: &Ajustes) -> Linea {
    let (id, nombre) = ("Juego", t("Juego", "Game"));
    if a.juego.join(JUEGO).is_file() {
        Linea {
            id,
            nombre,
            nivel: Nivel::Bien,
            texto: t("Encontrado", "Found").into(),
        }
    } else {
        Linea {
            id,
            nombre,
            nivel: Nivel::Falta,
            texto: t(
                "No lo encuentro. Pulsa Cambiar y elige su carpeta.",
                "Not found. Press Change and pick its folder.",
            )
            .into(),
        }
    }
}

/// The mod's files in its folder. A missing PureDark only matters with alternate eyes.
pub fn mod_vr(carpeta: &Path, ojos_alternos: bool) -> Linea {
    let (id, nombre) = ("Mod", t("Mod de VR", "VR mod"));
    let falta = |f: &str| !carpeta.join(f).is_file();
    let necesarios: Vec<&str> = NECESARIOS.into_iter().filter(|f| falta(f)).collect();
    let (nivel, texto) = if !necesarios.is_empty() {
        let l = necesarios.join(", ");
        (
            Nivel::Falta,
            format!(
                "{} {l}",
                t(
                    "Falta en la carpeta del mod:",
                    "Missing from the mod folder:"
                )
            ),
        )
    } else if ojos_alternos && falta(PUREDARK) {
        (
            Nivel::Aviso,
            t(
                "Sin PureDark se verá menos fluido.",
                "Less smooth without PureDark.",
            )
            .into(),
        )
    } else if falta(HUD) {
        (
            Nivel::Aviso,
            format!(
                "{} {HUD}.",
                t(
                    "Se puede jugar, pero falta",
                    "You can play, but this is missing:"
                )
            ),
        )
    } else {
        (Nivel::Bien, t("Completo", "Complete").into())
    };
    Linea {
        id,
        nombre,
        nivel,
        texto,
    }
}

/// The headset program Windows has set for OpenXR.
pub fn gafas(activo: Option<PathBuf>) -> Linea {
    let (id, nombre) = ("Gafas", t("Gafas", "Headset"));
    let Some(ruta) = activo else {
        return Linea {
            id,
            nombre,
            nivel: Nivel::Falta,
            texto: t(
                "Windows no tiene ningún programa de gafas activo (OpenXR).",
                "Windows has no active headset program (OpenXR).",
            )
            .into(),
        };
    };
    if !ruta.is_file() {
        return Linea {
            id,
            nombre,
            nivel: Nivel::Falta,
            texto: t(
                "El programa de gafas activo ya no está instalado.",
                "The active headset program is no longer installed.",
            )
            .into(),
        };
    }
    Linea {
        id,
        nombre,
        nivel: Nivel::Bien,
        texto: format!(
            "{} {}. {}",
            t("Por", "Through"),
            nombre_de_gafas(&ruta),
            t("Conéctalas antes de jugar.", "Connect it before you play.")
        ),
    }
}

pub fn nombre_de_gafas(ruta: &Path) -> String {
    let t = ruta.to_string_lossy().to_lowercase();
    for (trozo, nombre) in [
        ("virtual", "Virtual Desktop"),
        ("steam", "SteamVR"),
        ("oculus", "Meta Quest Link"),
        ("pico", "Pico"),
        ("varjo", "Varjo"),
    ] {
        if t.contains(trozo) {
            return nombre.into();
        }
    }
    ruta.file_stem()
        .map_or_else(|| "OpenXR".into(), |s| s.to_string_lossy().into_owned())
}

pub fn todo(a: &Ajustes, mods: &Path) -> Vec<Linea> {
    vec![
        motor(a),
        juego(a),
        mod_vr(mods, a.ojos_alternos),
        gafas(sistema::openxr_activo()),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn la_version_sale_del_changelog() {
        assert_eq!(
            version_de("# Changelog\n\n## 0.9.2 - Flat frame\n## 0.9.1").as_deref(),
            Some("0.9.2")
        );
        assert_eq!(version_de("## [v1.0]\n").as_deref(), Some("1.0"));
        assert_eq!(version_de("# Changelog\n## Unreleased\n"), None);
    }

    #[test]
    fn sirven_los_dos_vodka() {
        let d = std::env::temp_dir().join(format!("gta6vr-motor-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        let a = Ajustes {
            vodka: d.clone(),
            ..Ajustes::default()
        };
        assert_eq!((motor_en(&d), motor(&a).nivel), (None, Nivel::Falta));
        std::fs::write(d.join("vodka.exe"), b"x").unwrap();
        assert_eq!(motor_en(&d), Some(d.join("vodka.exe")));
        assert_eq!((motor(&a).nombre, motor(&a).nivel), ("VODKA", Nivel::Bien));
        std::fs::write(d.join("vodka-continued.exe"), b"x").unwrap();
        assert_eq!(motor_en(&d), Some(d.join("vodka-continued.exe")));
        assert_eq!(
            (motor(&a).nombre, motor(&a).id),
            ("vodka-continued", "VODKA")
        );
        std::fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn las_gafas_tienen_nombre() {
        let n = nombre_de_gafas(Path::new(
            r"C:\Program Files\Virtual Desktop Streamer\OpenXR\virtualdesktop-openxr.json",
        ));
        assert_eq!(n, "Virtual Desktop");
        assert_eq!(gafas(None).nivel, Nivel::Falta);
    }

    #[test]
    fn sin_los_archivos_del_mod_no_se_juega() {
        let d = std::env::temp_dir().join(format!("gta6vr-prueba-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        assert_eq!(mod_vr(&d, false).nivel, Nivel::Falta);
        for f in NECESARIOS {
            std::fs::write(d.join(f), b"x").unwrap();
        }
        assert_eq!(mod_vr(&d, false).nivel, Nivel::Aviso);
        std::fs::write(d.join(HUD), b"x").unwrap();
        // PureDark is only needed for alternate eyes.
        assert_eq!(
            (mod_vr(&d, false).nivel, mod_vr(&d, true).nivel),
            (Nivel::Bien, Nivel::Aviso)
        );
        std::fs::write(d.join(PUREDARK), b"x").unwrap();
        assert_eq!(mod_vr(&d, true).nivel, Nivel::Bien);
        std::fs::remove_dir_all(&d).unwrap();
    }
}
