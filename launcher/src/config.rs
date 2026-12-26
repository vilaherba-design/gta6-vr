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

/// The smooth profile: a smaller picture, nearer to the shape each eye sees. Measured on an RTX 4090 it saves
/// about 3.5 ms a frame; the title's quality levels, all at their lowest, only 1 ms. The engine takes few sizes
/// (it refuses 3200x1800, for one).
pub const FLUIDO: &[(&str, &str)] = &[
    ("LARP_RESOLUTION", "2880x1920"),
    // The window of another size is not remembered for the game without the headset.
    ("LARP_WINDOW_MEMORY", "0"),
];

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
    /// The smooth profile, for more frames ([`FLUIDO`]).
    pub fluido: bool,
    /// Leave DLSS 5 as it is in VODKA instead of turning it off in VR (`dlss5.rs`). Only in the file.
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
