//! Launcher of the GTA VI VR mod (vivr) on VODKA. Changes nothing in VODKA or the game, except DLSS 5 while the
//! game starts (`dlss5.rs`), which it puts back.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod archivos;
mod bajar;
mod config;
mod dlss5;
mod estado;
mod idioma;
mod jugar;
mod opciones;
mod pagina;
mod sistema;
mod tresd;

use std::cell::RefCell;
use std::path::PathBuf;
use std::process::Child;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use config::{Ajustes, CALIDADES, ORDEN};
use estado::Nivel;
use idioma::{es, t};
use opciones::Archivos;
use pagina::Paginas;
use slint::{ComponentHandle, ModelRc, SharedString, Timer, TimerMode, VecModel};

slint::include_modules!();

struct App {
    casa: PathBuf,
    ajustes: Ajustes,
    juego: Option<Child>,
    /// Downloading PureDark's add-on.
    bajando: bool,
    paginas: Paginas,
}

/// Whether a game opened by something else is running, and whether that is being watched (not while playing from
/// here): asking Windows takes too long for the window's own thread while someone drags a bar.
static OTRO_JUEGO: AtomicBool = AtomicBool::new(false);
static VIGILAR: AtomicBool = AtomicBool::new(true);

impl App {
    fn archivo(&self) -> PathBuf {
        self.casa.join("gta6-vr.json")
    }
    /// `mods-vr` beside the program or, if it is not there, `mods` (as in the zip).
    fn mods(&self) -> PathBuf {
        let propia = self.casa.join("mods-vr");
        if propia.is_dir() {
            propia
        } else {
            self.casa.join("mods")
        }
    }
    /// Whether the game is open, from here or not.
    fn abierto(&self) -> bool {
        self.juego.is_some() || OTRO_JUEGO.load(Ordering::Relaxed)
    }
    /// Shows the settings page, with the files as they are now.
    fn abrir_pagina(&mut self, v: &Ventana) {
        let (mods, abierto) = (self.mods(), self.abierto());
        let juego = self.ajustes.juego.join(estado::JUEGO).is_file();
        let juego = juego.then_some(self.ajustes.juego.as_path());
        self.paginas
            .abrir(v, &mods, juego, self.ajustes.ojos_alternos, abierto);
    }
    fn registro(&self) -> PathBuf {
        self.casa.join("ultima-partida.log")
    }
}

/// Shows the current state of everything in the window.
fn pintar(v: &Ventana, app: &App) {
    let lineas = estado::todo(&app.ajustes, &app.mods());
    let falta = lineas.iter().any(|l| l.nivel == Nivel::Falta);
    let filas: Vec<Fila> = lineas
        .into_iter()
        .map(|l| Fila {
            id: l.id.into(),
            nombre: l.nombre.into(),
            texto: l.texto.into(),
            nivel: match l.nivel {
                Nivel::Bien => 0,
                Nivel::Aviso => 1,
                Nivel::Falta => 2,
            },
            se_cambia: matches!(l.id, "VODKA" | "Juego"),
        })
        .collect();
    v.set_bajar_puredark(app.ajustes.ojos_alternos && !app.mods().join(estado::PUREDARK).is_file());
    v.set_bajando(app.bajando);
    v.set_filas(ModelRc::new(VecModel::from(filas)));
    let puesta = ORDEN.iter().position(|c| *c == app.ajustes.calidad);
    v.set_calidad(puesta.unwrap_or(0) as i32);
    v.set_mods_de_vodka(app.ajustes.mods_de_vodka);
    let iconos = opciones::iconos_quest();
    v.set_iconos_quest(Archivos::abrir(&app.mods(), None).valor(iconos) != 0.0);
    v.set_tresd(app.ajustes.ojos_alternos as i32);
    v.set_perfil(app.ajustes.fluido as i32);
    v.set_listo(!falta);
    if app.juego.is_none() {
        v.set_jugando(false);
    }
}

/// The settings pages: moving between them and what is changed in them.
fn conectar_paginas(v: &Ventana, app: &Rc<RefCell<App>>) {
    let con = |f: fn(&Ventana, &mut App)| {
        let (w, app) = (v.as_weak(), app.clone());
        move || {
            if let Some(v) = w.upgrade() {
                f(&v, &mut app.borrow_mut());
            }
        }
    };
    let mostrar = con(|v, a| {
        v.set_mensaje("".into());
        v.set_se_deshace(false);
        if pagina::a_la_vista(v) {
            a.abrir_pagina(v);
            v.invoke_arriba();
        } else {
            pintar(v, a);
        }
    });
    let mostrar = Rc::new(mostrar);
    {
        let (w, m) = (v.as_weak(), mostrar.clone());
        v.on_ir(move |i| {
            if let Some(v) = w.upgrade() {
                v.set_pagina(i);
                v.set_buscado("".into());
                m();
            }
        });
    }
    {
        let w = v.as_weak();
        v.on_busqueda(move |x| {
            // Only spaces is no search.
            if let Some(v) = w.upgrade().filter(|_| x.trim().is_empty()) {
                v.set_buscado("".into());
            }
            mostrar();
        });
    }
    {
        let (w, app) = (v.as_weak(), app.clone());
        v.on_cambiar(move |id, x| {
            if let Some(v) = w.upgrade() {
                let a = &mut *app.borrow_mut();
                a.paginas.cambiar(&v, id, x, a.ajustes.ojos_alternos);
            }
        });
    }
    {
        let (w, app) = (v.as_weak(), app.clone());
        v.on_reponer(move |id| {
            if let Some(v) = w.upgrade() {
                let a = &mut *app.borrow_mut();
                a.paginas.reponer(&v, id, a.ajustes.ojos_alternos);
            }
        });
    }
    v.on_reponer_pagina(con(|v, a| {
        a.paginas.reponer_varios(v, false, a.ajustes.ojos_alternos)
    }));
    v.on_reponer_todo(con(|v, a| {
        a.paginas.reponer_varios(v, true, a.ajustes.ojos_alternos)
    }));
    v.on_deshacer(con(|v, a| a.paginas.deshacer(v, a.ajustes.ojos_alternos)));
}

fn main() -> Result<(), slint::PlatformError> {
    let casa = std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(PathBuf::from))
        .unwrap_or_default();
    let ajustes = Ajustes::leer(&casa.join("gta6-vr.json"));
    let app = Rc::new(RefCell::new(App {
        casa,
        ajustes,
        juego: None,
        bajando: false,
        paginas: Paginas::default(),
    }));

    let v = Ventana::new()?;
    v.global::<Idioma>().set_es(es());
    v.set_version(env!("CARGO_PKG_VERSION").into());
    v.set_calidades(ModelRc::new(VecModel::from(
        ORDEN
            .iter()
            .map(|i| SharedString::from(t(CALIDADES[*i].0, CALIDADES[*i].1)))
            .collect::<Vec<_>>(),
    )));
    app.borrow().paginas.preparar(&v);
    pintar(&v, &app.borrow());

    let cambiar = {
        let (w, app) = (v.as_weak(), app.clone());
        move |f: &dyn Fn(&mut Ajustes)| {
            let Some(v) = w.upgrade() else { return };
            let mut a = app.borrow_mut();
            f(&mut a.ajustes);
            if let Err(e) = a.ajustes.guardar(&a.archivo()) {
                v.set_mensaje(
                    format!(
                        "{} {e}",
                        t(
                            "No he podido guardar los ajustes:",
                            "Could not save the settings:"
                        )
                    )
                    .into(),
                );
            }
            pintar(&v, &a);
        }
    };
    let cambiar = Rc::new(cambiar);

    {
        let c = cambiar.clone();
        v.on_elegir_calidad(move |i| {
            c(&|a| a.calidad = ORDEN[(i.max(0) as usize).min(ORDEN.len() - 1)])
        });
    }
    {
        let c = cambiar.clone();
        v.on_elegir_tresd(move |i| c(&|a| a.ojos_alternos = i == 1));
    }
    {
        let c = cambiar.clone();
        v.on_elegir_perfil(move |i| c(&|a| a.fluido = i == 1));
    }
    {
        let c = cambiar.clone();
        v.on_elegir_mods(move |si| c(&|a| a.mods_de_vodka = si));
    }
    {
        let (w, app) = (v.as_weak(), app.clone());
        v.on_elegir_iconos(move |si| {
            let Some(v) = w.upgrade() else { return };
            let a = app.borrow();
            let valor = if si { 1.0 } else { 0.0 };
            let r = Archivos::abrir(&a.mods(), None).poner(&[(opciones::iconos_quest(), valor)]);
            v.set_mensaje(
                match r {
                    Err(e) => format!(
                        "{} {e}",
                        t(
                            "No he podido guardar el ajuste:",
                            "Could not save the setting:"
                        )
                    ),
                    Ok(_) if si => t(
                        "La próxima vez que juegues verás los botones de las Quest.",
                        "Next time you play you will see the Quest buttons.",
                    )
                    .into(),
                    Ok(_) => t(
                        "La próxima vez que juegues verás los botones de Xbox.",
                        "Next time you play you will see the Xbox buttons.",
                    )
                    .into(),
                }
                .into(),
            );
            pintar(&v, &a);
        });
    }
    {
        let (c, w) = (cambiar.clone(), v.as_weak());
        v.on_buscar(move |cual| {
            let vodka = cual == "VODKA";
            let archivo = if vodka {
                "vodka-continued.exe / vodka.exe"
            } else {
                estado::JUEGO
            };
            let Some(d) = rfd::FileDialog::new()
                .set_title(format!(
                    "{} {archivo}",
                    t("Elige la carpeta donde está", "Pick the folder that has")
                ))
                .pick_folder()
            else {
                return;
            };
            if (vodka && estado::motor_en(&d).is_some()) || (!vodka && d.join(archivo).is_file()) {
                c(&|a| {
                    if vodka {
                        a.vodka = d.clone()
                    } else {
                        a.juego = d.clone()
                    }
                });
            } else if let Some(v) = w.upgrade() {
                v.set_mensaje(
                    format!(
                        "{} {archivo}.",
                        t("En esa carpeta no está", "That folder does not have")
                    )
                    .into(),
                );
            }
        });
    }
    conectar_paginas(&v, &app);
    {
        let (w, app) = (v.as_weak(), app.clone());
        v.on_bajar(move || {
            let Some(v) = w.upgrade() else { return };
            let mut a = app.borrow_mut();
            if a.bajando {
                return;
            }
            a.bajando = true;
            v.set_bajando(true);
            v.set_mensaje(t("Descargando PureDark de la página de su autor en GitHub (9 MB)…", "Downloading PureDark from its author's GitHub page (9 MB)…").into());
            let (w, mods) = (w.clone(), a.mods());
            std::thread::spawn(move || {
                let r = bajar::puredark(&mods);
                let _ = w.upgrade_in_event_loop(move |v| v.invoke_bajado(match r {
                    Ok(()) => t("PureDark instalado. Ya puedes jugar con ojos alternos.", "PureDark installed. You can play with alternate eyes."),
                    Err(bajar::Fallo::Red) => t("No he podido descargar PureDark. Mira tu conexión y prueba otra vez.", "Could not download PureDark. Check your connection and try again."),
                    Err(bajar::Fallo::Distinto) => t("Lo descargado no es el archivo que espera el mod, así que no lo he instalado.", "The download is not the file the mod expects, so it was not installed."),
                    Err(bajar::Fallo::Disco) => t("No he podido guardar PureDark en la carpeta del mod.", "Could not save PureDark in the mod folder."),
                }.into()));
            });
        });
    }
    {
        let (w, app) = (v.as_weak(), app.clone());
        v.on_bajado(move |mensaje| {
            let Some(v) = w.upgrade() else { return };
            let mut a = app.borrow_mut();
            a.bajando = false;
            v.set_mensaje(mensaje);
            pintar(&v, &a);
        });
    }
    {
        let app = app.clone();
        v.on_abrir(move |que| {
            let a = app.borrow();
            let r = match que.as_str() {
                "mods" => a.mods(),
                "registro" => a.mods().join("vivr_host.log"),
                "mod" => a.mods().join("vivr.toml"),
                _ => a.mods().join("vivr_host.toml"),
            };
            sistema::abrir(&if r.exists() { r } else { a.mods() });
        });
    }
    {
        let (w, app) = (v.as_weak(), app.clone());
        v.on_jugar(move || {
            let Some(v) = w.upgrade() else { return };
            let mut a = app.borrow_mut();
            v.set_se_deshace(false);
            if sistema::vodka_abierto() {
                v.set_mensaje(t("Ya hay un juego abierto con VODKA. Ciérralo antes de jugar en VR.", "VODKA already has a game open. Close it before you play in VR.").into());
                return;
            }
            if let Err(e) = tresd::aplicar(&a.mods(), a.ajustes.ojos_alternos) {
                v.set_mensaje(format!("{} {e}", t("No he podido escribir los ajustes del mod:", "Could not write the mod's settings:")).into());
                return;
            }
            let dlss5 = if a.ajustes.dlss5 {
                dlss5::reponer(&a.casa)
            } else {
                dlss5::apagar(&a.casa, &a.ajustes.vodka.join("data"))
            };
            match jugar::arrancar(&a.ajustes, &a.mods(), &a.registro()) {
                Ok(p) => {
                    a.juego = Some(p);
                    v.set_jugando(true);
                    if pagina::a_la_vista(&v) {
                        a.abrir_pagina(&v);
                    }
                    // Not a reason to stay without playing: DLSS 5 only makes VR slower.
                    v.set_mensaje(match dlss5 {
                        Ok(()) => t("Abriendo el juego. Al empezar prepara la imagen y puede tardar varios minutos: no lo cierres.", "Opening the game. It prepares the picture first and that can take several minutes: do not close it.").into(),
                        Err(e) => format!("{} {e}", t("Abriendo el juego, pero no he podido cambiar el ajuste de DLSS 5:", "Opening the game, but the DLSS 5 setting could not be changed:")).into(),
                    });
                }
                Err(e) => {
                    let _ = dlss5::reponer(&a.casa);
                    v.set_mensaje(format!("{} {e}", t("No he podido abrir el juego:", "Could not open the game:")).into());
                }
            }
        });
    }

    // What a session that ended badly left changed.
    {
        let a = app.borrow();
        dlss5::vigilar(&a.casa, &a.registro(), sistema::vodka_abierto);
    }

    // `GTA6-VR.exe --jugar`: starts the game without a click (for a shortcut).
    if std::env::args().any(|x| x == "--jugar") && v.get_listo() {
        v.invoke_jugar();
    }

    std::thread::spawn(|| loop {
        if VIGILAR.load(Ordering::Relaxed) {
            OTRO_JUEGO.store(sistema::vodka_abierto(), Ordering::Relaxed);
        }
        std::thread::sleep(Duration::from_secs(2));
    });

    // Every 2 s: whether the game has closed and, if not playing, the state again.
    let reloj = Timer::default();
    {
        let (w, app) = (v.as_weak(), app.clone());
        reloj.start(TimerMode::Repeated, Duration::from_secs(2), move || {
            let Some(v) = w.upgrade() else { return };
            let mut a = app.borrow_mut();
            let fin = a.juego.as_mut().and_then(|p| p.try_wait().ok().flatten());
            if let Some(s) = fin {
                a.juego = None;
                v.set_mensaje(
                    if s.success() {
                        t("Juego cerrado.", "Game closed.").to_string()
                    } else {
                        format!(
                            "{} ({}). {}",
                            t(
                                "El juego se ha cerrado con un fallo",
                                "The game closed with an error"
                            ),
                            s.code().unwrap_or(-1),
                            t(
                                "Los detalles están en ultima-partida.log.",
                                "The details are in ultima-partida.log."
                            )
                        )
                    }
                    .into(),
                );
            }
            let jugando = a.juego.is_some();
            dlss5::vigilar(&a.casa, &a.registro(), || {
                jugando || sistema::vodka_abierto()
            });
            let ajustes = pagina::a_la_vista(&v);
            VIGILAR.store(a.juego.is_none(), Ordering::Relaxed);
            if ajustes {
                v.set_jugando(a.juego.is_some());
                if a.paginas.vieja(a.abierto()) {
                    a.abrir_pagina(&v);
                }
            } else if a.juego.is_none() {
                pintar(&v, &a);
            }
        });
    }
    let r = v.run();
    // Window closed while the game was still starting: without a window, until DLSS 5 is back as it was.
    let a = app.borrow();
    while dlss5::pendiente(&a.casa) && sistema::vodka_abierto() {
        dlss5::vigilar(&a.casa, &a.registro(), || true);
        std::thread::sleep(Duration::from_secs(1));
    }
    dlss5::vigilar(&a.casa, &a.registro(), sistema::vodka_abierto);
    r
}
