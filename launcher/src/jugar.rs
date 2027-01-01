//! Starts GTA VI in VR with VODKA without touching its files: everything goes in environment variables.

use std::ffi::OsString;
use std::fs::File;
use std::io::Read;
use std::os::windows::process::CommandExt;
use std::path::Path;
use std::process::{Child, Command, Stdio};

use crate::config::{Ajustes, FLUIDO};
use crate::estado::{motor_en, JUEGO, MOTORES};
use crate::sistema::SIN_VENTANA;

/// A text only a vodka-continued with the Quest controllers' icons has (the name it gives to one of
/// their looks).
const ICONOS_QUEST: &[u8] = b"platform_ques";

/// Whether the program `motor` has `marca` in it.
fn lleva(motor: &Path, marca: &[u8]) -> bool {
    let Ok(mut f) = File::open(motor) else {
        return false;
    };
    let mut trozo = vec![0u8; 1 << 20];
    // What is kept of the piece before, for a text cut in two.
    let mut hay = 0;
    loop {
        match f.read(&mut trozo[hay..]) {
            Ok(0) | Err(_) => return false,
            Ok(n) => {
                let fin = hay + n;
                if trozo[..fin].windows(marca.len()).any(|w| w == marca) {
                    return true;
                }
                hay = fin.min(marca.len() - 1);
                trozo.copy_within(fin - hay..fin, 0);
            }
        }
    }
}

/// The game's button icons (`LARP_PROMPTS`): the Quest controllers' where the program has them (one
/// without them would take the word for none at all), or else an Xbox pad's.
fn iconos(motor: Option<&Path>) -> &'static str {
    if motor.is_some_and(|m| lleva(m, ICONOS_QUEST)) {
        "quest"
    } else {
        "xbox"
    }
}

/// The variables for VODKA (those of play_vr_vodka.cmd plus our own mods folder).
pub fn entorno(a: &Ajustes, mods: &Path) -> Vec<(&'static str, OsString)> {
    let en = |s: &str| a.vodka.join(s).into_os_string();
    let mut v: Vec<(&'static str, OsString)> = vec![
        ("LARP_CACHE_DIR", en("cache")),
        ("LARP_DATA_DIR", en("data")),
        ("LARP_DLSS_PATH", en("dlss")),
        // Only the VR mods: those in `VODKA\mods` are left as they are.
        ("LARP_MODS_DIR", mods.as_os_str().to_owned()),
        (
            "LARP_MODS_DIR_ONLY",
            if a.mods_de_vodka { "0" } else { "1" }.into(),
        ),
        ("LARP_UPSCALER_SCALE", format!("{}", a.escala()).into()),
    ];
    for (k, x) in [
        ("LARP_FRAME_RATE", "60"),
        ("LARP_DS_TRIGGERS", "1"),
        ("LARP_PROMPTS", iconos(motor_en(&a.vodka).as_deref())),
        ("LARP_TRAINER", "1"),
        // The headset controllers come in through XInput: with SDL they do nothing.
        ("LARP_SDL", "0"),
        // In VR, no generated frames and no screen effects that cause sickness.
        ("LARP_FRAME_GENERATION", "off"),
        ("LARP_MFG_UNLOCKER", "0"),
        ("LARP_DEPTH_OF_FIELD", "0"),
        ("LARP_AIM_VIGNETTE", "0"),
        ("LARP_DARK_EDGES", "0"),
        ("LARP_HEAT_HAZE", "0"),
        ("LARP_MIP_BIAS", "auto-soft"),
        ("LARP_D3D12_DRED", "1"),
    ] {
        v.push((k, x.into()));
    }
    if a.fluido {
        v.extend(FLUIDO.iter().map(|(k, x)| (*k, x.into())));
    }
    if !a.mods_de_vodka {
        // VISE sits beside VODKA as xinput1_4.dll, out of the mods folder: it is told not to start.
        v.push(("VISE_XINPUT_NO_BOOTSTRAP", "1".into()));
    }
    v
}

/// Opens the game. Its output goes to `registro`.
pub fn arrancar(a: &Ajustes, mods: &Path, registro: &Path) -> std::io::Result<Child> {
    let log = File::create(registro)?;
    Command::new(motor_en(&a.vodka).unwrap_or_else(|| a.vodka.join(MOTORES[0])))
        .arg("run")
        .arg(a.juego.join(JUEGO))
        .args(["--execute", "--", "-skipToIIS"])
        .envs(entorno(a, mods))
        .current_dir(&a.juego)
        .stdin(Stdio::null())
        .stdout(log.try_clone()?)
        .stderr(log)
        .creation_flags(SIN_VENTANA)
        .spawn()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn los_iconos_son_los_que_el_motor_lleva() {
        let d = std::env::temp_dir().join(format!("gta6vr-iconos-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        let motor = d.join(MOTORES[0]);
        assert_eq!(iconos(None), "xbox");
        assert_eq!(iconos(Some(&motor)), "xbox");
        // Anywhere in the file, cut in two between two reads too.
        let mut bytes = vec![b'p'; 3 << 20];
        std::fs::write(&motor, &bytes).unwrap();
        assert_eq!(iconos(Some(&motor)), "xbox");
        for en in [0, (1 << 20) - 5, (3 << 20) - ICONOS_QUEST.len()] {
            bytes.fill(b'p');
            bytes[en..en + ICONOS_QUEST.len()].copy_from_slice(ICONOS_QUEST);
            std::fs::write(&motor, &bytes).unwrap();
            assert_eq!(iconos(Some(&motor)), "quest", "{en}");
        }
        let a = Ajustes {
            vodka: d.clone(),
            ..Ajustes::default()
        };
        let v = entorno(&a, Path::new("m"));
        assert!(v.iter().any(|(n, x)| *n == "LARP_PROMPTS" && x == "quest"));
        std::fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn el_entorno_lleva_los_mods_aparte() {
        let mut a = Ajustes {
            vodka: r"C:\V".into(),
            juego: r"C:\J".into(),
            calidad: 2,
            ..Ajustes::default()
        };
        let de = |a: &Ajustes, k: &str| {
            entorno(a, Path::new(r"D:\mods-vr"))
                .into_iter()
                .find(|(n, _)| *n == k)
                .unwrap()
                .1
        };
        assert_eq!(de(&a, "LARP_MODS_DIR"), r"D:\mods-vr");
        assert_eq!(de(&a, "LARP_MODS_DIR_ONLY"), "1");
        assert_eq!(de(&a, "LARP_UPSCALER_SCALE"), "0.67");
        assert_eq!(de(&a, "LARP_DATA_DIR"), r"C:\V\data");
        assert_eq!(de(&a, "LARP_SDL"), "0");
        for (k, x) in FLUIDO {
            let hay = |a: &Ajustes| {
                entorno(a, Path::new("m"))
                    .iter()
                    .any(|(n, v)| n == k && v == x)
            };
            assert!(!hay(&a), "{k}");
            a.fluido = true;
            assert!(hay(&a), "{k}");
            a.fluido = false;
        }
        a.mods_de_vodka = true;
        assert_eq!(de(&a, "LARP_MODS_DIR_ONLY"), "0");
    }
}
