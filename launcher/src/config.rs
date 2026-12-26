//! What the launcher remembers (`gta6-vr.json`, beside the program).

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

/// DLSS quality: the size the game draws at before upscaling.
pub const CALIDADES: [(&str, &str, f32); 4] = [
    ("Rendimiento", "Performance", 0.5),
    ("Equilibrado (recomendado)", "Balanced (recommended)", 0.58),
    ("Calidad", "Quality", 0.67),
    ("Ultra rendimiento", "Ultra performance", 0.33),
];

/// What the smooth profile puts in VODKA's settings for the session (`prestado.rs`).
// PENDING: the values come from the measurements.
pub const FLUIDO: &[(&str, &str)] = &[
    ("global_illumination_quality", "medium"),
    ("tree_quality", "low"),
];

/// What the smooth profile gives to VODKA in environment variables.
pub const FLUIDO_ENTORNO: &[(&str, &str)] = &[("LARP_RR", "0")];

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Ajustes {
    pub vodka: PathBuf,
    pub juego: PathBuf,
    /// Index into [`CALIDADES`].
    pub calidad: usize,
    /// Also load the mods in VODKA's own `mods` folder.
    pub mods_de_vodka: bool,
    /// The 3D: `false` normal (one picture and its depth), `true` alternate eyes (`tresd.rs`).
    pub ojos_alternos: bool,
    /// The smooth profile: lower graphics in the VR session, for more frames ([`FLUIDO`]).
    pub fluido: bool,
    /// Leave DLSS 5 as it is in VODKA instead of turning it off in VR (`prestado.rs`). Only in the file.
    pub dlss5: bool,
}

impl Default for Ajustes {
    fn default() -> Self {
        let local = std::env::var_os("LOCALAPPDATA")
            .map(PathBuf::from)
            .unwrap_or_default();
        Ajustes {
            vodka: local.join("VODKA"),
            juego: PathBuf::new(),
            calidad: 1,
            mods_de_vodka: false,
            ojos_alternos: false,
            fluido: false,
            dlss5: false,
        }
    }
}

impl Ajustes {
    pub fn leer(archivo: &Path) -> Ajustes {
        let mut a: Ajustes = std::fs::read_to_string(archivo)
            .ok()
            .and_then(|t| serde_json::from_str(t.trim_start_matches('\u{feff}')).ok())
            .unwrap_or_default();
        if a.calidad >= CALIDADES.len() {
            a.calidad = Ajustes::default().calidad;
        }
        a
    }

    pub fn guardar(&self, archivo: &Path) -> std::io::Result<()> {
        // To a separate file first: an interrupted write does not break the settings.
        let nuevo = archivo.with_extension("json.nuevo");
        std::fs::write(
            &nuevo,
            serde_json::to_string_pretty(self).map_err(std::io::Error::other)?,
        )?;
        std::fs::rename(nuevo, archivo)
    }

    pub fn escala(&self) -> f32 {
        CALIDADES.get(self.calidad).unwrap_or(&CALIDADES[0]).2
    }
}
