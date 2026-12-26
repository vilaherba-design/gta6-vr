//! Settings of VODKA lent to the VR session: DLSS 5 ("Neural Rendering") off and, with the smooth profile, lower
//! graphics. The game played on the monitor keeps its own.
//!
//! VODKA has no launch variable for them, only keys of `data\<title>\settings.ini`, which it reads once, when the
//! game starts. So they are written just before starting and put back as soon as VODKA's log says that it has read
//! the file, or when the game has closed. What has to be put back is written to `dlss5-pendiente.json` first (the
//! name of launcher 0.2.3, which only knew DLSS 5): if the launcher, the game or the PC stops in between, the next
//! run of the launcher does it. If the game restarts itself later on, the new one reads the user's own values again.

use std::io::{self, ErrorKind, Write};
use std::ops::Range;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

const DLSS5: (&str, &str) = ("neural_rendering", "off");

/// A key of a settings file, what it said and what the session puts.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
struct Cambio {
    archivo: PathBuf,
    // The notes of launcher 0.2.3 have neither `clave` nor `puesto`.
    #[serde(default = "clave_antigua")]
    clave: String,
    /// `None`: the file did not have the key.
    valor: Option<String>,
    #[serde(default = "puesto_antiguo")]
    puesto: String,
}

fn clave_antigua() -> String {
    DLSS5.0.into()
}

fn puesto_antiguo() -> String {
    DLSS5.1.into()
}

fn nota(casa: &Path) -> PathBuf {
    casa.join("dlss5-pendiente.json")
}

/// Where the value of the key is in the text. As in VODKA: the last line with the key counts, sections do not, and
/// `;` and `#` start a comment.
fn donde(texto: &str, clave: &str) -> Option<Range<usize>> {
    let mut inicio = 0;
    let mut hallado = None;
    for linea in texto.split_inclusive('\n') {
        let limpia = linea.trim_start_matches('\u{feff}').trim_start();
        if !limpia.starts_with([';', '#', '[']) {
            if let Some((k, v)) = limpia.split_once('=') {
                if k.trim() == clave {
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

/// The line added for a key that the file does not have. Always the same, so that it can be found and taken out.
fn linea_nueva(texto: &str, clave: &str, valor: &str) -> String {
    let nl = if texto.contains("\r\n") { "\r\n" } else { "\n" };
    // The break goes in front: a file that does not end in one comes back the same.
    format!("{nl}{clave} = {valor}")
}

/// `texto` with another value in the key, which is added at the end if it is not there. Everything else stays.
fn con_valor(texto: &str, clave: &str, valor: &str) -> String {
    match donde(texto, clave) {
        Some(r) => format!("{}{valor}{}", &texto[..r.start], &texto[r.end..]),
        None => format!("{texto}{}", linea_nueva(texto, clave, valor)),
    }
}

/// `texto` without the line that [`con_valor`] added. If it was rewritten meanwhile, the key goes to `default`,
/// which is the same to VODKA as not having it.
fn sin_clave(texto: &str, clave: &str, puesto: &str) -> String {
    let linea = linea_nueva(texto, clave, puesto);
    match texto.rfind(&linea) {
        Some(i)
            if texto[i + linea.len()..].is_empty()
                || texto[i + linea.len()..].starts_with(['\r', '\n']) =>
        {
            format!("{}{}", &texto[..i], &texto[i + linea.len()..])
        }
        _ => con_valor(texto, clave, "default"),
    }
}

/// Whether the session's value has to replace the user's: never to raise something already lower.
fn hace_falta(clave: &str, ahora: Option<&str>, puesto: &str) -> bool {
    let ahora = ahora.unwrap_or("");
    let suyo = ["", "default"]
        .iter()
        .any(|v| ahora.eq_ignore_ascii_case(v));
    if clave == DLSS5.0 {
        // Off unless asked for.
        return !suyo && !["off", "0"].iter().any(|v| ahora.eq_ignore_ascii_case(v));
    }
    let nivel = |v: &str| {
        const NIVELES: [&str; 6] = ["off", "low", "medium", "high", "ultra", "on"];
        NIVELES
            .iter()
            .position(|n| v.eq_ignore_ascii_case(n))
            .map(|i| i as f32)
            .or_else(|| v.trim_end_matches('%').parse().ok())
    };
    match (nivel(ahora), nivel(puesto)) {
        (Some(a), Some(p)) if !suyo => a > p,
        _ => true,
    }
}

/// Writes a file through another one beside it, so that a cut never leaves it half written. With `antes`, only
/// if the file still says that: VODKA's own change made meanwhile is not lost.
fn escribir(archivo: &Path, antes: Option<&str>, texto: &str) -> io::Result<()> {
    // The process number: two launchers never write to the same one.
    let mut nombre = archivo.as_os_str().to_owned();
    nombre.push(format!(".{}.gta6vr", std::process::id()));
    let nuevo = PathBuf::from(nombre);
    let r = (|| {
        let mut f = std::fs::File::create(&nuevo)?;
        f.write_all(texto.as_bytes())?;
        f.sync_all()?;
        drop(f);
        if antes.is_some_and(|a| std::fs::read_to_string(archivo).ok().as_deref() != Some(a)) {
            return Err(io::Error::other("the file changed while saving"));
        }
        std::fs::rename(&nuevo, archivo)
    })();
    if r.is_err() {
        let _ = std::fs::remove_file(&nuevo);
    }
    r
}

fn anotar(casa: &Path, cambios: &[Cambio]) -> io::Result<()> {
    let texto = serde_json::to_string_pretty(cambios).map_err(io::Error::other)?;
    escribir(&nota(casa), None, &texto)
}

/// What the note says. One that cannot be understood is put aside: it must not block every later session.
fn anotado(casa: &Path) -> io::Result<Vec<Cambio>> {
    let nota = nota(casa);
    let texto = match std::fs::read(&nota) {
        Ok(t) => t,
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => return Err(e),
    };
    match serde_json::from_slice(&texto) {
        Ok(c) => Ok(c),
        Err(_) => {
            std::fs::rename(&nota, nota.with_extension("mal"))?;
            Ok(Vec::new())
        }
    }
}

/// Whether there is something that can be put back now.
pub fn pendiente(casa: &Path) -> bool {
    nota(casa).is_file() && anotado(casa).is_ok_and(|c| c.iter().any(|c| c.archivo.is_file()))
}

/// Puts `valores` in the settings of every title in VODKA's `data`, for the session about to start.
fn prestar(casa: &Path, datos: &Path, valores: &[(&str, &str)]) -> io::Result<()> {
    // What an earlier session left goes back first: its values are the ones to keep.
    reponer(casa)?;
    let carpetas = match std::fs::read_dir(datos) {
        Ok(c) => c,
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(()),
        Err(e) => return Err(e),
    };
    // Files that are not there now (another disk, a moved folder) stay in the note.
    let mut cambios = anotado(casa)?;
    let mut textos = Vec::new();
    for carpeta in carpetas {
        let carpeta = carpeta?;
        let archivo = carpeta.path().join("settings.ini");
        // `00000000` is where VODKA kept a title without a number. It may copy that file to the title's folder
        // when it starts, and the copy would keep the session's values.
        if carpeta.file_name() == "00000000" || !archivo.is_file() {
            continue;
        }
        let texto = std::fs::read_to_string(&archivo)?;
        let mut nuevo = texto.clone();
        cambios.retain(|c| c.archivo != archivo);
        for (clave, puesto) in valores {
            let valor = donde(&texto, clave).map(|r| texto[r].to_string());
            if hace_falta(clave, valor.as_deref(), puesto) {
                nuevo = con_valor(&nuevo, clave, puesto);
                cambios.push(Cambio {
                    archivo: archivo.clone(),
                    clave: clave.to_string(),
                    valor,
                    puesto: puesto.to_string(),
                });
            }
        }
        if nuevo != texto {
            textos.push((archivo, texto, nuevo));
        }
    }
    if textos.is_empty() {
        return Ok(());
    }
    anotar(casa, &cambios)?;
    for (archivo, antes, nuevo) in &textos {
        if let Err(e) = escribir(archivo, Some(antes), nuevo) {
            let _ = reponer(casa);
            return Err(e);
        }
    }
    Ok(())
}

/// Before starting the game: DLSS 5 off unless `dlss5`, and the smooth profile's values with `fluido`.
pub fn preparar(casa: &Path, datos: &Path, dlss5: bool, fluido: bool) -> io::Result<()> {
    let mut valores = Vec::new();
    if !dlss5 {
        valores.push(DLSS5);
    }
    if fluido {
        valores.extend(crate::config::FLUIDO);
    }
    prestar(casa, datos, &valores)
}

/// Puts the keys of one file back.
fn reponer_archivo(archivo: &Path, cambios: &[&Cambio]) -> io::Result<()> {
    let antes = std::fs::read_to_string(archivo)?;
    let mut texto = antes.clone();
    // Backwards: the lines added come out from the last one.
    for c in cambios.iter().rev() {
        // Any other value was chosen meanwhile in the game's menu: it stays.
        if !donde(&texto, &c.clave).is_some_and(|r| texto[r].eq_ignore_ascii_case(&c.puesto)) {
            continue;
        }
        texto = match &c.valor {
            Some(v) => con_valor(&texto, &c.clave, v),
            None => sin_clave(&texto, &c.clave, &c.puesto),
        };
    }
    if texto == antes {
        return Ok(());
    }
    escribir(archivo, Some(&antes), &texto)
}

/// Puts back what [`preparar`] changed. What fails stays in the note, to try again later; a file that is not
/// there is not an error.
pub fn reponer(casa: &Path) -> io::Result<()> {
    let cambios = anotado(casa)?;
    if cambios.is_empty() {
        return match std::fs::remove_file(nota(casa)) {
            Err(e) if e.kind() != ErrorKind::NotFound => Err(e),
            _ => Ok(()),
        };
    }
    let mut archivos: Vec<&PathBuf> = Vec::new();
    for c in &cambios {
        if !archivos.contains(&&c.archivo) {
            archivos.push(&c.archivo);
        }
    }
    let mut quedan = Vec::new();
    let mut fallo = Ok(());
    for archivo in archivos {
        let suyos: Vec<&Cambio> = cambios.iter().filter(|c| c.archivo == *archivo).collect();
        if let Err(e) = reponer_archivo(archivo, &suyos) {
            quedan.extend(suyos.into_iter().cloned());
            if e.kind() != ErrorKind::NotFound {
                fallo = Err(e);
            }
        }
    }
    if quedan.is_empty() {
        std::fs::remove_file(nota(casa))?;
    } else if quedan != cambios {
        anotar(casa, &quedan)?;
    }
    fallo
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

/// Puts the settings back when they no longer matter to the game in `registro`. `abierto` is only asked with something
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
        preparar(&casa, &datos, false, false).unwrap();
        assert_eq!(
            lee(&ini),
            INI.replace("rendering = on ;", "rendering = off ;")
        );
        assert!(pendiente(&casa));
        // Opened again after a crash: the value to keep is still the first one.
        preparar(&casa, &datos, false, false).unwrap();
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
            preparar(&casa, &datos, false, false).unwrap();
            assert!(!pendiente(&casa));
            assert_eq!(lee(&ini), t);
            std::fs::remove_dir_all(&casa).unwrap();
        }
        let (casa, datos, ini) = montar("sin-clave", "hdr = on\n");
        preparar(&casa, &datos, false, false).unwrap();
        preparar(&casa, &casa.join("not-there"), false, false).unwrap();
        assert_eq!(
            (pendiente(&casa), lee(&ini).as_str()),
            (false, "hdr = on\n")
        );
        std::fs::remove_dir_all(&casa).unwrap();
    }

    #[test]
    fn se_respeta_lo_cambiado_durante_la_partida() {
        let (casa, datos, ini) = montar("menu", INI);
        preparar(&casa, &datos, false, false).unwrap();
        // Other options changed in the game's menu are kept.
        std::fs::write(&ini, lee(&ini).replace("hdr = off", "hdr = on")).unwrap();
        reponer(&casa).unwrap();
        assert_eq!(lee(&ini), INI.replace("hdr = off", "hdr = on"));
        preparar(&casa, &datos, false, false).unwrap();
        std::fs::write(&ini, "neural_rendering = default\n").unwrap();
        reponer(&casa).unwrap();
        assert_eq!(lee(&ini), "neural_rendering = default\n");
        std::fs::remove_dir_all(&casa).unwrap();
    }

    #[test]
    fn vuelve_al_leerlo_el_juego_o_al_cerrarse() {
        let (casa, datos, ini) = montar("vigilar", INI);
        let registro = casa.join("ultima-partida.log");
        preparar(&casa, &datos, false, false).unwrap();
        vigilar(&casa, &registro, || true);
        std::fs::write(&registro, "settings: could not\npreparing\n").unwrap();
        vigilar(&casa, &registro, || true);
        assert!(pendiente(&casa), "the game has not read it yet");
        std::fs::write(&registro, format!("preparing\r\n{LINEA}\r\n")).unwrap();
        vigilar(&casa, &registro, || true);
        assert_eq!((pendiente(&casa), lee(&ini).as_str()), (false, INI));
        // Closed before reading it.
        std::fs::write(&registro, "").unwrap();
        preparar(&casa, &datos, false, false).unwrap();
        vigilar(&casa, &registro, || false);
        assert_eq!((pendiente(&casa), lee(&ini).as_str()), (false, INI));
        vigilar(&casa, &registro, || panic!("nothing to put back"));
        std::fs::remove_dir_all(&casa).unwrap();
    }

    #[test]
    fn un_archivo_que_falla_no_frena_a_los_demas() {
        let (casa, datos, ini) = montar("fallos", INI);
        let otro = datos.join("0000BEEF").join("settings.ini");
        std::fs::create_dir_all(otro.parent().unwrap()).unwrap();
        std::fs::write(&otro, INI).unwrap();
        preparar(&casa, &datos, false, false).unwrap();
        // One cannot be read, the other goes back; the note keeps the first.
        std::fs::write(&otro, [0xff, 0xfe, 0]).unwrap();
        assert!(reponer(&casa).is_err());
        assert_eq!((pendiente(&casa), lee(&ini).as_str()), (true, INI));
        // It is not there for now: nothing to wait for, and another session can start.
        let lejos = casa.join("away");
        std::fs::write(&otro, INI.replace("= on ;", "= off ;")).unwrap();
        std::fs::rename(&otro, &lejos).unwrap();
        assert!(!pendiente(&casa));
        preparar(&casa, &datos, false, false).unwrap();
        reponer(&casa).unwrap();
        assert_eq!(lee(&ini), INI);
        std::fs::rename(&lejos, &otro).unwrap();
        assert!(pendiente(&casa));
        reponer(&casa).unwrap();
        assert_eq!((pendiente(&casa), lee(&otro).as_str()), (false, INI));
        // A broken note is put aside.
        std::fs::write(nota(&casa), "{").unwrap();
        preparar(&casa, &datos, false, false).unwrap();
        reponer(&casa).unwrap();
        assert_eq!((nota(&casa).exists(), lee(&ini).as_str()), (false, INI));
        std::fs::remove_dir_all(&casa).unwrap();
    }

    #[test]
    fn la_carpeta_sin_numero_no_se_toca() {
        let (casa, datos, _) = montar("sin-numero", "hdr = on\n");
        let cero = datos.join("00000000").join("settings.ini");
        std::fs::create_dir_all(cero.parent().unwrap()).unwrap();
        std::fs::write(&cero, INI).unwrap();
        preparar(&casa, &datos, false, false).unwrap();
        assert_eq!((pendiente(&casa), lee(&cero).as_str()), (false, INI));
        std::fs::remove_dir_all(&casa).unwrap();
    }

    #[test]
    fn el_perfil_fluido_vuelve_byte_a_byte() {
        // With and without a line break at the end, and with each kind of break.
        for ini in [
            INI.to_string(),
            INI.trim_end().to_string(),
            INI.replace("\r\n", "\n"),
        ] {
            let (casa, datos, archivo) = montar("fluido", &ini);
            preparar(&casa, &datos, false, true).unwrap();
            let puesto = lee(&archivo);
            for (k, v) in crate::config::FLUIDO {
                assert_eq!(donde(&puesto, k).map(|r| &puesto[r]), Some(*v), "{k}");
            }
            assert_eq!(&puesto[donde(&puesto, DLSS5.0).unwrap()], "off");
            // A crash and another start in between: the values to keep are still the first ones.
            preparar(&casa, &datos, false, true).unwrap();
            assert_eq!(lee(&archivo), puesto);
            reponer(&casa).unwrap();
            assert_eq!(lee(&archivo), ini);
            assert!(!nota(&casa).exists());
            std::fs::remove_dir_all(&casa).unwrap();
        }
    }

    #[test]
    fn el_perfil_no_sube_lo_que_ya_esta_mas_bajo() {
        for (ahora, puesto, si) in [
            (None, "low", true),
            (Some("default"), "low", true),
            (Some("ULTRA"), "medium", true),
            (Some("low"), "medium", false),
            (Some("medium"), "medium", false),
            (Some("on"), "off", true),
            (Some("off"), "off", false),
            (Some("0.5"), "0.75", false),
            (Some("100%"), "80%", true),
        ] {
            assert_eq!(
                hace_falta("tree_quality", ahora, puesto),
                si,
                "{ahora:?} {puesto}"
            );
        }
    }

    #[test]
    fn una_linea_reescrita_por_el_juego_queda_en_default() {
        let puesto = con_valor("[picture]\nhdr = off\n", "tree_quality", "low");
        // VODKA rewrites the file on any change in its menu: with a break at the end, and maybe with a comment.
        assert_eq!(
            sin_clave(&format!("{puesto}\n"), "tree_quality", "low"),
            "[picture]\nhdr = off\n\n"
        );
        let otra = puesto.replace("quality = low", "quality=low ; mine");
        let r = sin_clave(&otra, "tree_quality", "low");
        assert_eq!(&r[donde(&r, "tree_quality").unwrap()], "default");
    }

    #[test]
    fn se_entiende_la_nota_del_lanzador_0_2_3() {
        let (casa, datos, ini) = montar("nota-antigua", &INI.replace("= on ;", "= off ;"));
        let vieja = serde_json::json!([{ "archivo": ini, "valor": "on" }]);
        std::fs::write(nota(&casa), vieja.to_string()).unwrap();
        assert!(pendiente(&casa));
        reponer(&casa).unwrap();
        assert_eq!(lee(&ini), INI);
        // DLSS 5 kept on: only the profile's keys are touched.
        preparar(&casa, &datos, true, true).unwrap();
        let t = lee(&ini);
        assert_eq!(&t[donde(&t, DLSS5.0).unwrap()], "on");
        reponer(&casa).unwrap();
        assert_eq!(lee(&ini), INI);
        std::fs::remove_dir_all(&casa).unwrap();
    }
}
