//! DLSS 5 ("Neural Rendering") off for the VR session only.
//!
//! VODKA has no launch variable for it, only the key `neural_rendering` of `data\<title>\settings.ini`, which
//! it reads once, when the game starts. So the key is set to `off` just before starting and put back as soon as
//! VODKA's log says that it has read the file, or when the game has closed. What has to be put back is written
//! to `dlss5-pendiente.json` first: if the launcher, the game or the PC stops in between, the next run of the
//! launcher does it.

use std::io::{self, ErrorKind, Write};
use std::ops::Range;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

const CLAVE: &str = "neural_rendering";

/// A settings file and the value it had.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
struct Cambio {
    archivo: PathBuf,
    valor: String,
}

fn nota(casa: &Path) -> PathBuf {
    casa.join("dlss5-pendiente.json")
}

/// Where the value of the key is in the text. As in VODKA: the last line with the key counts, and `;` and `#`
/// start a comment.
fn donde(texto: &str) -> Option<Range<usize>> {
    let mut inicio = 0;
    let mut hallado = None;
    for linea in texto.split_inclusive('\n') {
        let limpia = linea.trim_start_matches('\u{feff}').trim_start();
        if !limpia.starts_with([';', '#', '[']) {
            if let Some((k, v)) = limpia.split_once('=') {
                if k.trim() == CLAVE {
                    let desde = inicio + linea.len() - v.trim_start().len();
                    let valor = v.trim_start().split([';', '#']).next().unwrap_or("");
                    hallado = Some(desde..desde + valor.trim_end().len());
                }
            }
        }
        inicio += linea.len();
    }
    hallado
}

/// `texto` with another value in the key. Everything else stays as it is.
fn con_valor(texto: &str, valor: &str) -> Option<String> {
    let r = donde(texto)?;
    Some(format!("{}{valor}{}", &texto[..r.start], &texto[r.end..]))
}

/// Writes a file through another one beside it, so that a cut never leaves it half written.
fn escribir(archivo: &Path, texto: &str) -> io::Result<()> {
    let mut nombre = archivo.as_os_str().to_owned();
    nombre.push(".gta6vr");
    let nuevo = PathBuf::from(nombre);
    let r = std::fs::File::create(&nuevo)
        .and_then(|mut f| {
            f.write_all(texto.as_bytes())?;
            f.sync_all()
        })
        .and_then(|()| std::fs::rename(&nuevo, archivo));
    if r.is_err() {
        let _ = std::fs::remove_file(&nuevo);
    }
    r
}

pub fn pendiente(casa: &Path) -> bool {
    nota(casa).is_file()
}

/// Turns DLSS 5 off in the settings of every title in VODKA's `data` that has it on.
pub fn apagar(casa: &Path, datos: &Path) -> io::Result<()> {
    // What an earlier session left goes back first: its value is the one to keep.
    reponer(casa)?;
    let carpetas = match std::fs::read_dir(datos) {
        Ok(c) => c,
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(()),
        Err(e) => return Err(e),
    };
    let mut cambios = Vec::new();
    let mut nuevos = Vec::new();
    for carpeta in carpetas {
        let archivo = carpeta?.path().join("settings.ini");
        if !archivo.is_file() {
            continue;
        }
        let texto = std::fs::read_to_string(&archivo)?;
        let Some(r) = donde(&texto) else { continue };
        let valor = texto[r].to_string();
        if ["", "off", "0", "default"]
            .iter()
            .any(|v| valor.eq_ignore_ascii_case(v))
        {
            continue;
        }
        nuevos.extend(con_valor(&texto, "off"));
        cambios.push(Cambio { archivo, valor });
    }
    if cambios.is_empty() {
        return Ok(());
    }
    let texto = serde_json::to_string_pretty(&cambios).map_err(io::Error::other)?;
    escribir(&nota(casa), &texto)?;
    for (c, nuevo) in cambios.iter().zip(&nuevos) {
        if let Err(e) = escribir(&c.archivo, nuevo) {
            let _ = reponer(casa);
            return Err(e);
        }
    }
    Ok(())
}

/// Puts back what [`apagar`] changed. On an error the note stays, to try again later.
pub fn reponer(casa: &Path) -> io::Result<()> {
    let nota = nota(casa);
    let texto = match std::fs::read_to_string(&nota) {
        Ok(t) => t,
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(()),
        Err(e) => return Err(e),
    };
    let cambios: Vec<Cambio> = serde_json::from_str(&texto).map_err(io::Error::other)?;
    for c in cambios {
        let ahora = match std::fs::read_to_string(&c.archivo) {
            Ok(t) => t,
            Err(e) if e.kind() == ErrorKind::NotFound => continue,
            Err(e) => return Err(e),
        };
        // Any other value was chosen meanwhile in the game's menu: it stays.
        let apagado = donde(&ahora).is_some_and(|r| ahora[r].eq_ignore_ascii_case("off"));
        if let (true, Some(nuevo)) = (apagado, con_valor(&ahora, &c.valor)) {
            escribir(&c.archivo, &nuevo)?;
        }
    }
    std::fs::remove_file(nota)
}

/// Whether VODKA's log already has the line it writes after reading `settings.ini`:
/// `settings       <file>: 12 of 80 options set: ...`.
fn leido(registro: &str) -> bool {
    registro.lines().any(|l| {
        l.starts_with("settings ")
            && l.contains("settings.ini: ")
            && (l.contains(" options set") || l.contains("every option at default"))
    })
}

/// Puts DLSS 5 back when it no longer matters to the game in `registro`. `abierto` is only asked with something
/// to put back.
pub fn vigilar(casa: &Path, registro: &Path, abierto: impl FnOnce() -> bool) {
    if !pendiente(casa) {
        return;
    }
    let ya = std::fs::read(registro).is_ok_and(|t| leido(&String::from_utf8_lossy(&t)));
    if ya || !abierto() {
        // If it fails (another program has the file open), the next round tries again.
        let _ = reponer(casa);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const INI: &str = "\u{feff}; neural_rendering = no\r\n[picture]\r\nneural_rendering_scale = 50%\r\nneural_rendering = on ; mine\r\nhdr = off\r\n";
    const LINEA: &str =
        "settings       C:\\V\\data\\7952987A\\settings.ini: 2 of 80 options set: hdr=off";

    /// A launcher folder and a `data` with one title.
    fn montar(nombre: &str, ini: &str) -> (PathBuf, PathBuf, PathBuf) {
        let casa =
            std::env::temp_dir().join(format!("gta6vr-dlss5-{nombre}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&casa);
        let datos = casa.join("data");
        std::fs::create_dir_all(datos.join("7952987A")).unwrap();
        std::fs::create_dir_all(datos.join("empty")).unwrap();
        let archivo = datos.join("7952987A").join("settings.ini");
        std::fs::write(&archivo, ini).unwrap();
        (casa, datos, archivo)
    }

    fn lee(p: &Path) -> String {
        std::fs::read_to_string(p).unwrap()
    }

    #[test]
    fn se_apaga_y_vuelve_igual() {
        let (casa, datos, ini) = montar("vuelta", INI);
        apagar(&casa, &datos).unwrap();
        assert_eq!(
            lee(&ini),
            INI.replace("rendering = on ;", "rendering = off ;")
        );
        assert!(pendiente(&casa));
        // Opened again after a crash: the value to keep is still the first one.
        apagar(&casa, &datos).unwrap();
        reponer(&casa).unwrap();
        assert_eq!(lee(&ini), INI);
        assert!(!pendiente(&casa));
        reponer(&casa).unwrap();
        std::fs::remove_dir_all(&casa).unwrap();
    }

    #[test]
    fn lo_que_ya_estaba_apagado_no_se_toca() {
        for v in ["off", "default", ""] {
            let t = format!("neural_rendering = on\nneural_rendering = {v}\n");
            let (casa, datos, ini) = montar("apagado", &t);
            apagar(&casa, &datos).unwrap();
            assert!(!pendiente(&casa));
            assert_eq!(lee(&ini), t);
            std::fs::remove_dir_all(&casa).unwrap();
        }
        let (casa, datos, ini) = montar("sin-clave", "hdr = on\n");
        apagar(&casa, &datos).unwrap();
        apagar(&casa, &casa.join("not-there")).unwrap();
        assert_eq!(
            (pendiente(&casa), lee(&ini).as_str()),
            (false, "hdr = on\n")
        );
        std::fs::remove_dir_all(&casa).unwrap();
    }

    #[test]
    fn se_respeta_lo_cambiado_durante_la_partida() {
        let (casa, datos, ini) = montar("menu", INI);
        apagar(&casa, &datos).unwrap();
        // Other options changed in the game's menu are kept.
        std::fs::write(&ini, lee(&ini).replace("hdr = off", "hdr = on")).unwrap();
        reponer(&casa).unwrap();
        assert_eq!(lee(&ini), INI.replace("hdr = off", "hdr = on"));
        apagar(&casa, &datos).unwrap();
        std::fs::write(&ini, "neural_rendering = default\n").unwrap();
        reponer(&casa).unwrap();
        assert_eq!(lee(&ini), "neural_rendering = default\n");
        std::fs::remove_dir_all(&casa).unwrap();
    }

    #[test]
    fn vuelve_al_leerlo_el_juego_o_al_cerrarse() {
        let (casa, datos, ini) = montar("vigilar", INI);
        let registro = casa.join("ultima-partida.log");
        apagar(&casa, &datos).unwrap();
        vigilar(&casa, &registro, || true);
        std::fs::write(&registro, "settings: could not\npreparing\n").unwrap();
        vigilar(&casa, &registro, || true);
        assert!(pendiente(&casa), "the game has not read it yet");
        std::fs::write(&registro, format!("preparing\r\n{LINEA}\r\n")).unwrap();
        vigilar(&casa, &registro, || true);
        assert_eq!((pendiente(&casa), lee(&ini).as_str()), (false, INI));
        // Closed before reading it.
        std::fs::write(&registro, "").unwrap();
        apagar(&casa, &datos).unwrap();
        vigilar(&casa, &registro, || false);
        assert_eq!((pendiente(&casa), lee(&ini).as_str()), (false, INI));
        vigilar(&casa, &registro, || panic!("nothing to put back"));
        std::fs::remove_dir_all(&casa).unwrap();
    }
}
