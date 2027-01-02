//! The VR menu and its messages in Spanish when Windows is in Spanish, as the launcher does
//! (`launcher/src/idioma.rs`); in English otherwise. `menu_language = "es"` / `"en"` chooses by hand.
//!
//! The code keeps the English text where it is used, and [`t`] looks its Spanish up here. A text
//! without one stays in English, and the tests name it: whoever adds or changes a row in
//! `vrmenu.rs` adds its line here. A line nobody uses any more does no harm.

use core::sync::atomic::{AtomicU8, Ordering};

const UNKNOWN: u8 = 0;
const ENGLISH: u8 = 1;
const SPANISH: u8 = 2;

static LANGUAGE: AtomicU8 = AtomicU8::new(UNKNOWN);

/// The `menu_language` setting: "es", "en", or anything else for Windows' own.
pub(crate) fn choose(word: Option<&str>) {
    let w = word.unwrap_or("").trim().trim_matches('"');
    let to = if w.eq_ignore_ascii_case("es") {
        SPANISH
    } else if w.eq_ignore_ascii_case("en") || !windows_in_spanish() {
        ENGLISH
    } else {
        SPANISH
    };
    LANGUAGE.store(to, Ordering::Relaxed);
    viper::log!(
        "vr menu: in {} (menu_language = {})",
        if to == SPANISH { "Spanish" } else { "English" },
        if w.is_empty() { "auto" } else { w }
    );
}

/// Whether the texts go in Spanish (English until [`choose`] has run).
pub(crate) fn on() -> bool {
    LANGUAGE.load(Ordering::Relaxed) == SPANISH
}

/// The language of Windows' own windows; its low 10 bits are the language without the country
/// (0x0A: Spanish). English when it cannot be asked.
fn windows_in_spanish() -> bool {
    type GetUserDefaultUILanguage = unsafe extern "system" fn() -> u16;
    // SAFETY: a documented function of Windows, without parameters, in either DLL.
    unsafe {
        let Some(f) = viper::host::resolve_proc("kernelbase.dll", "GetUserDefaultUILanguage")
            .or_else(|| viper::host::resolve_proc("kernel32.dll", "GetUserDefaultUILanguage"))
        else {
            return false;
        };
        let f: GetUserDefaultUILanguage = core::mem::transmute(f);
        f() & 0x3ff == 0x0a
    }
}

/// `english` in the menu's language.
pub(crate) fn t(english: &'static str) -> &'static str {
    if on() {
        spanish(english).unwrap_or(english)
    } else {
        english
    }
}

fn spanish(english: &str) -> Option<&'static str> {
    TEXTS.iter().find(|(e, _)| *e == english).map(|(_, s)| *s)
}

#[rustfmt::skip]
static TEXTS: &[(&str, &str)] = &[
    // The first page.
    ("VR on", "VR encendida"),
    ("Turns VR on or off (same as Numpad0).", "Enciende o apaga la VR (como Num 0)."),
    ("Recenter", "Recentrar"),
    ("Look straight ahead, standing or sitting as you play, and press A (same as Numpad5).",
        "Mira al frente, de pie o sentado como juegues, y pulsa A (como Num 5)."),
    ("Picture", "Imagen"),
    ("Field of view, size and delay of the picture in the headset, 3D depth.",
        "Campo de visión, tamaño y retraso de la imagen en las gafas, y relieve."),
    ("HUD", "HUD"),
    ("The floating panel with the game's HUD and menus.", "El panel flotante con el HUD y los menús del juego."),
    ("Controllers", "Mandos"),
    ("Vibration, dead zone and turning.", "Vibración, zona muerta, giro y manos."),
    ("Body", "Cuerpo"),
    ("Calibrate your height and arms, camera leads, the head.", "Calibrar tu altura y tus brazos, la vista y la cabeza."),
    ("Weapons", "Armas"),
    ("Two hands, aim dot, kick, reloading and throwing by hand.",
        "Dos manos, punto de impacto, retroceso y recarga a mano."),
    ("Game", "Juego"),
    ("Sharp picture, sidestep, body turn.", "Imagen nítida, andar de lado, giro del cuerpo."),
    ("Being tested", "En pruebas"),
    ("New things to try, not sure yet. All of them come turned off.",
        "Novedades para probar, aún sin confirmar. Todas vienen apagadas."),
    ("Close", "Cerrar"),
    ("Closes the menu (also B or Ctrl+Alt+M). Everything is saved at once.",
        "Cierra el menú (también B o Ctrl+Alt+M). Todo se guarda al momento."),

    // Being tested.
    ("Steady lamps", "Lámparas fijas"),
    ("Lamps at the edge of the view no longer go off and on by themselves. May cost some smoothness.",
        "Las lámparas del borde de la vista ya no se apagan y encienden solas. Puede restar fluidez."),
    ("Hands at real size", "Manos a tamaño real"),
    ("The game draws the characters a little larger or smaller than their skeletons. This puts the hands right on your controllers (2 to 4 cm).",
        "El juego dibuja a los personajes algo más grandes o pequeños que su esqueleto. Esto pone las manos justo en tus mandos (2 a 4 cm)."),
    ("Real punches", "Puñetazos de verdad"),
    ("A fist hurts whoever it touches, where it touches them; an open hand pushes them; both fists before your face stop blows.",
        "El puño daña a quien toca y donde lo toca; la mano abierta empuja; los dos puños ante la cara paran golpes."),
    ("Drag people by hand", "Arrastrar a gente"),
    ("Close an empty hand's grip on somebody who lies there to take hold of them and drag them; let go in a swing to throw them.",
        "Cierra el agarre con la mano vacía sobre alguien tendido para arrastrarlo; suéltalo con impulso y sale lanzado."),
    ("People stagger", "Gente se tambalea"),
    ("A passer-by you run into is pushed away, harder the faster you were.",
        "Si chocas con alguien por la calle, sale empujado según lo rápido que ibas."),
    ("Goods off shelves", "Coger de estantes"),
    ("Hands also take the small things a shop keeps on its shelves; what stands on them comes down too. It needs picking things up to be on.",
        "Las manos cogen también lo pequeño de los estantes de las tiendas, y cae lo que tenía encima. Necesita «Coger objetos»."),
    ("Swim with your arms", "Nadar con los brazos"),
    ("In the water, push back with your hands to swim the way you look. The stick works as ever.",
        "En el agua, empuja hacia atrás con las manos y nadas hacia donde miras. La palanca sigue igual."),
    ("Horn on the wheel", "Claxon en el volante"),
    ("Push the middle of the steering wheel with an open hand to sound the horn (as the left stick's click: nitrous in a car that has it).",
        "Empuja el centro del volante con la mano abierta y suena el claxon (como hundir la palanca izquierda: óxido nitroso si lo lleva)."),

    // Picture.
    ("Field of view", "Campo de visión"),
    ("How much wider than the headset the game draws (1.10 = 10 % more). If the world moves when you turn your head, change it.",
        "Cuánto más ancho que las gafas dibuja el juego (1,10 = un 10 % más). Si el mundo se mueve al girar la cabeza, cámbialo."),
    ("Picture size", "Tamaño de imagen"),
    ("Makes the game's picture bigger or smaller in the headset (1.00 = as the field of view says).",
        "Agranda o encoge la imagen del juego en las gafas (1,00 = la que dice el campo de visión)."),
    ("Delay", "Retraso"),
    ("Frames of delay between turning your head and seeing it. If the picture shakes when you turn, try another value.",
        "Imágenes de retraso entre girar la cabeza y verlo. Si la imagen tiembla al girar, prueba otro valor."),
    ("Prediction", "Predicción"),
    ("Predicts the head pose this many milliseconds ahead.", "Adelanta la posición de la cabeza estos milisegundos."),
    ("3D depth", "Relieve"),
    ("Depth taken from the game's depth buffer (costs some performance).",
        "Relieve sacado de la profundidad del juego (cuesta algo de rendimiento)."),
    ("Depth strength", "Cantidad de relieve"),
    ("How much depth the 3D gives (with 3D depth on).", "Cuánto relieve se ve (con «Relieve» encendido)."),
    ("Mode", "Modo"),
    ("Auto", "Auto"),
    ("Screen", "Pantalla"),
    ("VR", "VR"),
    ("Auto: VR when turned on, a flat screen in menus (and in cutscenes, without Scenes in 3D).",
        "Auto: VR al encenderla y pantalla plana en los menús (y en las escenas, sin «Escenas en 3D»)."),
    ("Screen distance", "Pantalla: distancia"),
    ("How far away the flat screen hangs (menus).", "A qué distancia está la pantalla plana (menús)."),
    ("Screen width", "Pantalla: ancho"),
    ("The width of the flat screen.", "El ancho de la pantalla plana."),
    ("Scenes in 3D", "Escenas en 3D"),
    ("You are inside the game's cutscenes and look round with your head. Off: the flat screen.",
        "Estás dentro de las escenas del juego y miras con la cabeza. Apagado: pantalla plana."),
    ("Look", "Aspecto"),
    ("Contrast, colour, shadows and sharpening. You see each change at once.",
        "Contraste, color, sombras y nitidez. Cada cambio se ve al momento."),
    ("Contrast", "Contraste"),
    ("More makes dark things darker and light ones lighter. 0: as the game draws it.",
        "Más alto oscurece lo oscuro y aclara lo claro. 0: como lo dibuja el juego."),
    ("Colour", "Color"),
    ("More makes colours stronger, the dull ones most. 0: as the game draws it.",
        "Más alto da colores más vivos, sobre todo a los apagados. 0: como lo dibuja el juego."),
    ("Shadows", "Sombras"),
    ("More lets you see better in the dark; less makes it deeper. 0: as the game draws it.",
        "Más alto deja ver mejor en lo oscuro; más bajo lo hace más profundo. 0: como lo dibuja el juego."),
    ("Sharpening", "Nitidez"),
    ("More looks crisper; too much draws hard edges and makes leaves and wires shimmer.",
        "Más alto se ve más definido; demasiado marca los bordes y hace temblar hojas y cables."),

    // HUD.
    ("Menu size", "Tamaño del menú"),
    ("Normal", "Normal"),
    ("Large", "Grande"),
    ("Double", "Doble"),
    ("The size of this menu. Bigger shows fewer rows at a time (they scroll by themselves).",
        "El tamaño de este menú. Más grande enseña menos filas a la vez (se desplazan solas)."),
    ("HUD panel", "Panel del HUD"),
    ("The game's HUD and menus on a separate sharp panel (with larp in VR UI mode).",
        "El HUD y los menús del juego en un panel nítido aparte (con larp en modo VR UI)."),
    ("Distance", "Distancia"),
    ("How far away the panel floats.", "A qué distancia flota el panel."),
    ("Size", "Tamaño"),
    ("The width of the panel.", "El ancho del panel."),
    ("Height", "Altura"),
    ("Moves the panel up or down from your eyes.", "Sube o baja el panel respecto a tus ojos."),
    ("Follow your gaze", "Seguir tu mirada"),
    ("The panel follows you when you look more than this many degrees to a side (0 = always in front).",
        "El panel te sigue cuando miras más de estos grados a un lado (0 = siempre delante)."),
    ("Radar on wrist", "Radar en la muñeca"),
    ("Look at the back of your left wrist, like a watch, to see the radar and your ammo.",
        "Mira el dorso de tu muñeca izquierda, como un reloj, y verás el radar y la munición."),
    ("Watch and subtitles", "Reloj y subtítulos"),
    ("The watch on your wrist, the police alert, the heartbeat, the rounds on the gun and the subtitles by who speaks.",
        "El reloj de la muñeca, el aviso de policía, el latido, las balas junto al arma y los subtítulos junto a quien habla."),
    ("Only on the wrist", "Solo en la muñeca"),
    ("What your wrist shows (radar, stars, ammo, health) is left out of the panel. The rest stays there.",
        "Lo que sale en tu muñeca (radar, estrellas, balas, vida) no sale en el panel. Lo demás sigue allí."),
    ("Watch on wrist", "Reloj en la muñeca"),
    ("On that same wrist, a watch with the game's hour, your health (outer ring), your armour (blue ring) and your wanted stars.",
        "En esa misma muñeca, un reloj con la hora del juego, tu vida (anillo de fuera), tu chaleco (anillo azul) y tus estrellas."),
    ("Police alert", "Aviso de policía"),
    ("With each new wanted star the watch flashes red and blue, and your left controller buzzes twice.",
        "Con cada estrella nueva el reloj parpadea en rojo y azul, y tu mando izquierdo vibra dos veces."),
    ("Heartbeat", "Latido"),
    ("With a quarter of your health or less, both controllers beat like a heart, faster the worse you are.",
        "Con un cuarto de vida o menos, los dos mandos laten como un corazón, más deprisa cuanto peor estás."),
    ("Rounds on the gun", "Balas junto al arma"),
    ("Hold your gun up and look at it to see beside it the rounds in it and those you carry. Never while you aim.",
        "Levanta el arma y mírala: a su lado verás las balas cargadas y las guardadas. Nunca mientras apuntas."),
    ("Subtitles by speaker", "Subtítulos al lado"),
    ("What people say is written under whoever says it. Your own lines, and phone calls, stay on the panel.",
        "Lo que dice la gente sale escrito debajo de quien lo dice. Lo tuyo y las llamadas siguen en el panel."),
    ("Hide the crosshair", "Ocultar la mira"),
    ("Hides the game's aiming cross in the middle of the panel: you aim with your hand.",
        "Oculta la cruz de apuntar del juego en el centro del panel: apuntas con la mano."),
    ("Brightness", "Brillo"),
    ("The brightness of the panel.", "El brillo del panel."),

    // Controllers.
    ("Vibration", "Vibración"),
    ("Strength of the controllers' vibration (0 = none).", "Fuerza de la vibración de los mandos (0 = ninguna)."),
    ("Dead zone", "Zona muerta"),
    ("How far the sticks must move before they count.", "Cuánto hay que mover las palancas para que cuenten."),
    ("Turn", "Giro"),
    ("Smooth", "Suave"),
    ("15°", "15°"),
    ("30°", "30°"),
    ("45°", "45°"),
    ("60°", "60°"),
    ("90°", "90°"),
    ("Right stick: the game's smooth turn, or snap turns of this many degrees (on foot, with the headset).",
        "Palanca derecha: el giro suave del juego, o a saltos de estos grados (a pie, con las gafas)."),
    ("Look back", "Mirar atrás"),
    ("Right stick pulled back: on foot you turn round, and in a vehicle you see what is behind while you hold it.",
        "Palanca derecha hacia ti: a pie te das la vuelta, y en un vehículo ves lo de atrás mientras la mantienes."),
    ("Each gun its own", "Cada arma, la suya"),
    ("Every kind of gun shakes the controllers its own way, and only the hands that hold it.",
        "Cada tipo de arma hace vibrar los mandos a su manera, y solo en las manos que la sujetan."),
    ("Steer by hand", "Volante con la mano"),
    ("In a vehicle: close the right grip to take hold of the wheel, and turn it with your hand.",
        "En un vehículo: cierra el agarre derecho para coger el volante y gíralo con la mano."),
    ("Both hands on wheel", "Volante a dos manos"),
    ("In a car the left grip takes the wheel too, with the hand on it. Anywhere else it draws your pistol.",
        "En un coche, el agarre izquierdo también coge el volante si la mano está en él. En otro sitio saca la pistola."),
    ("Weapon wheel in 3D", "Rueda de armas 3D"),
    ("The weapon wheel opens over the VR view. Off: the game goes to a flat screen while it is open.",
        "La rueda de armas se abre sobre la vista VR. Apagado: se ve en pantalla plana mientras está abierta."),
    ("Pick things up", "Coger objetos"),
    ("An empty hand by something small and loose feels a buzz: close the grip to take it, swing and let go to throw it.",
        "La mano vacía vibra junto a algo pequeño y suelto: cierra el agarre para cogerlo; suéltalo con impulso para lanzarlo."),
    ("Throw by hand", "Lanzar con la mano"),
    ("Grenades and bottles fly the way your arm throws them: hold the trigger, swing and let go. With the hand still, the game throws.",
        "Granadas y botellas vuelan según tu brazo: mantén el gatillo, da impulso y suelta. Con la mano quieta, lanza el juego."),

    // Game.
    ("Sharp picture", "Imagen nítida"),
    ("Removes motion blur, depth of field, vignette and aberration while VR is on.",
        "Quita el desenfoque de movimiento y de fondo, la viñeta y la aberración con la VR encendida."),
    ("Hide the body", "Ocultar el cuerpo"),
    ("Hides the character's whole body while VR is on.", "Oculta todo el cuerpo del personaje con la VR encendida."),
    ("Turn the body", "Girar el cuerpo"),
    ("Standing still, the body turns to where you look past the angle below.",
        "Parado, el cuerpo gira hacia donde miras al pasar el ángulo de abajo."),
    ("Turn angle", "Ángulo de giro"),
    ("How far you must look to a side, standing still, for the body to turn.",
        "Cuánto hay que mirar a un lado, parado, para que el cuerpo gire."),
    ("Sidestep", "Andar de lado"),
    ("On foot, the body keeps facing ahead when you walk sideways or backwards.",
        "A pie, el cuerpo sigue mirando al frente al andar de lado o hacia atrás."),
    ("Food from chest", "Comida del pecho"),
    ("Left hand to the left of your chest: close the grip and go straight up to your mouth to eat food or medicine you carry. Kept still, the grip opens the weapon wheel.",
        "Mano izquierda en el lado izquierdo del pecho: cierra el agarre y llévala a la boca para tomar la comida o medicina que lleves. Quieta, abre la rueda de armas."),
    ("Lean on the bike", "Inclinarse en moto"),
    ("On a motorbike or a bicycle, lean your body ahead or back to move the rider's weight.",
        "En moto o en bici, inclina el cuerpo adelante o atrás para mover el peso del piloto."),
    ("Turn with the chute", "Girar en paracaídas"),
    ("Under the parachute the view turns with the body. Off: it stays, and you turn your head.",
        "En paracaídas, la vista gira con el cuerpo. Apagado: se queda fija y giras tú la cabeza."),
    ("Doors by hand", "Puertas con la mano"),
    ("Close a grip on a door and move it with your hand, or push it open.",
        "Cierra el agarre en una puerta y muévela con la mano, o ábrela de un empujón."),
    ("Guide lights", "Luces de ayuda"),
    ("Low on rounds, a ring shows where to take the magazine and where it goes in; also on doors and things in reach.",
        "Con pocas balas, un anillo enseña dónde coger el cargador y dónde meterlo; también en puertas y objetos a mano."),

    // Body.
    ("Calibrate", "Calibrar"),
    ("Stand straight with your arms out to the sides and press A: measures your height and arms in 4 s and saves them.",
        "Ponte recto con los brazos en cruz y pulsa A: mide tu altura y tus brazos en 4 s y los guarda."),
    ("Your height (set by Calibrate; fine-tune it here). Uncalibrated, the character's height is used.",
        "Tu altura (la mide «Calibrar»; aquí la ajustas). Sin calibrar se usa la del personaje."),
    ("Arm length", "Largo del brazo"),
    ("From shoulder to wrist (set by Calibrate; fine-tune it here).",
        "Del hombro a la muñeca (lo mide «Calibrar»; aquí lo ajustas)."),
    ("Camera leads", "La cámara manda"),
    ("Like VRIK: the view is your head and the body follows it (otherwise the camera rides the character's head).",
        "Como VRIK: la vista es tu cabeza y el cuerpo la sigue (si no, la cámara va en la cabeza del personaje)."),
    ("Crouch and lean", "Agacharse, asomarse"),
    ("When you really crouch or lean, the view moves with you.", "Si te agachas o te asomas de verdad, la vista va contigo."),
    ("Body follows you", "El cuerpo te sigue"),
    ("The character's body crouches and leans when you do. Off, the body stays as the game poses it and only the view moves.",
        "El cuerpo del personaje se agacha y se inclina contigo. Apagado, queda como lo pone el juego y solo se mueve la vista."),
    ("Hide the head", "Ocultar la cabeza"),
    ("The character's head shrinks so it doesn't block the view.", "La cabeza del personaje se encoge para no tapar la vista."),
    ("Eye camera (test)", "Cámara ojos (prueba)"),
    ("Experimental: the view sits at the character's eyes, turned to where you look, smoothed against sickness.",
        "Experimental: la vista va en los ojos del personaje, girada hacia donde miras y suavizada para no marear."),
    ("Play seated", "Jugar sentado"),
    ("For playing in a chair: sit up straight and turn it on. The character stands; bend down to lower the view.",
        "Para jugar en una silla: siéntate recto y enciéndelo. El personaje está de pie; inclínate para bajar la vista."),
    ("Climb by hand", "Trepar con las manos"),
    ("On a ladder, close your hand on a rung (grip) and pull down to climb, push up to go down. The stick works too.",
        "En una escalera, cierra el agarre en un peldaño y tira abajo para subir; empuja arriba para bajar. La palanca también vale."),

    // Weapons.
    ("Virtual stock", "Culata virtual"),
    ("Off", "No"),
    ("Light", "Suave"),
    ("Medium", "Media"),
    ("Strong", "Fuerte"),
    ("A long gun held with both hands trembles less, as with its stock at your shoulder. Turning it is as quick as before.",
        "Un arma larga a dos manos tiembla menos, como con la culata en el hombro. Se gira igual de rápido que antes."),
    ("Tools in the hand", "Útiles en la mano"),
    ("Binoculars, rod and flashlight work with the triggers. Bring the binoculars to your eyes to look; right stick: zoom.",
        "Prismáticos, caña y linterna van con los gatillos. Acerca los prismáticos a los ojos para mirar; palanca derecha: aumento."),
    ("Minigame trigger", "Gatillo minijuegos"),
    ("Empty hands: tap the right trigger with your hand still and it is the game's (lock-pick gun). Slim jims and safes get the stick too.",
        "Manos vacías: pulsa el gatillo derecho varias veces sin mover la mano y es del juego (pistola ganzúa). La varilla y las cajas fuertes también tienen la palanca."),
    ("Rifle scope", "Mira telescópica"),
    ("Bring a sniper rifle to your eye and you see through its scope.",
        "Acerca un rifle de francotirador al ojo y ves por su mira."),
    ("Scope zoom", "Aumento de la mira"),
    ("How much the scope of a sniper rifle brings things closer.", "Cuánto acerca la mira de un rifle de francotirador."),
    ("Aim dot", "Punto de impacto"),
    ("A dot where the bullet from the gun in your hand will hit (also Ctrl+Num0).",
        "Un punto donde va a dar la bala del arma de tu mano (también Ctrl+Num 0)."),
    ("Weapon kick", "Retroceso"),
    ("How hard the gun jumps in your hands when you fire (0 = none). Held with both hands it jumps less.",
        "Cuánto salta el arma en tus manos al disparar (0 = nada). Con las dos manos salta menos."),
    ("Straight bullets", "Balas rectas"),
    ("Not shotguns", "Menos escopetas"),
    ("All guns", "Todas"),
    ("Your bullets go exactly where the gun points. Not shotguns: their pellets still spread. Off: the game's own spread.",
        "Las balas van justo donde apunta el arma. «Menos escopetas»: sus perdigones se abren. «No»: la dispersión del juego."),
    ("Shoot while jumping", "Disparar al saltar"),
    ("The gun stays in your hand when you jump or fall, and it fires. Off: the game puts it away until you land.",
        "El arma sigue en tu mano al saltar o caer, y dispara. Apagado: el juego la guarda hasta que tocas el suelo."),
    ("Knives and bats", "Cuchillos y bates"),
    ("Hold the right trigger and swing your arm fast to hit. Off: the right trigger attacks.",
        "Mantén el gatillo derecho y da el golpe con un gesto rápido. Apagado: ataca el gatillo derecho."),
    ("Reloading", "Recargar"),
    ("Magazines, slides, pumps and loose rounds, all with your hands.",
        "Cargadores, correderas, bombeo y cartuchos sueltos, todo con las manos."),
    ("Holding them", "Sujetarlas"),
    ("Both hands on long guns, the fingers, the long gun on your back.",
        "Las dos manos en las armas largas, los dedos y el arma larga a la espalda."),
    ("Weapon in hand", "Arma en la mano"),
    ("Move and turn the weapon you hold until it sits right in your hand. Each one keeps its own.",
        "Mueve y gira el arma que llevas hasta que quede bien en tu mano. Cada una guarda lo suyo."),

    // Weapons > Reloading.
    ("Magazine in hand", "Cargador en la mano"),
    ("Reloading by hand, you see the magazine come up from your belt and go into the gun.",
        "Al recargar a mano, ves el cargador salir del cinturón y entrar en el arma."),
    ("Empty one drops", "El vacío se cae"),
    ("With no rounds left, the empty magazine falls out of the gun and leaves it ready for the new one.",
        "Sin balas, el cargador vacío cae del arma y la deja lista para el nuevo."),
    ("Reload sounds", "Sonidos de recarga"),
    ("The game's magazine sounds when you reload by hand.", "Los sonidos de cargador del juego al recargar a mano."),
    ("Reload only by hand", "Recargar solo a mano"),
    ("The game no longer reloads for you: close your left grip at your belt to take a magazine, and put it in the gun.",
        "El juego ya no recarga por ti: cierra el agarre izquierdo en el cinturón, coge un cargador y mételo en el arma."),
    ("Pull the slide", "Tirar de corredera"),
    ("A pistol loaded from empty: draw the slide back with your left hand before you can fire.",
        "Pistola cargada desde vacía: tira de la corredera con la mano izquierda antes de disparar."),
    ("Pull the bolt", "Tirar del cerrojo"),
    ("A rifle or submachine gun loaded from empty: draw its own handle back with your left hand before you can fire.",
        "Rifle o subfusil cargado desde vacío: tira de su palanca con la mano izquierda antes de disparar."),
    ("Pump the shotgun", "Bombear la escopeta"),
    ("A pump shotgun: after every shot, draw the pump back and push it ahead with your left hand.",
        "Escopeta de bombeo: tras cada disparo, lleva la bomba atrás y adelante con la mano izquierda."),
    ("Rounds one by one", "Balas de una en una"),
    ("Shotguns and revolvers take one round at a time from your belt. Off: all of them at once.",
        "Escopetas y revólveres se cargan de una en una desde el cinturón. Apagado: todas a la vez."),
    ("Open the barrels", "Abrir los cañones"),
    ("Double-barrel shotguns: close your left grip on the barrels and pull down to open, load, and lift them to shut. X does it too.",
        "Escopetas de dos cañones: agarra los cañones con la izquierda y tira abajo para abrir; carga y súbelos para cerrar. También con X."),

    // Weapons > Holding them.
    ("Two-handed weapons", "Armas a dos manos"),
    ("With a long gun, your other hand holds the barrel when you bring it close.",
        "Con un arma larga, la otra mano sujeta el cañón cuando la acercas."),
    ("Fingers on each gun", "Dedos en cada arma"),
    ("Your left hand holds every gun with its own grip.", "Tu mano izquierda sujeta cada arma a su manera."),
    ("Long gun on back", "Larga a la espalda"),
    ("With a pistol or the phone out, the long gun goes on your back instead of in your left hand.",
        "Con la pistola o el móvil fuera, el arma larga va a la espalda y no a la mano izquierda."),

    // Weapons > Weapon in hand.
    ("Ahead or back", "Adelante o atrás"),
    ("Along the weapon. Hold it as if to aim while you change it.",
        "A lo largo del arma. Sujétala como para apuntar mientras lo cambias."),
    ("Up or down", "Arriba o abajo"),
    ("Towards its top.", "Hacia la parte de arriba del arma."),
    ("Right or left", "Derecha o izquierda"),
    ("More is to the right.", "Más es hacia la derecha."),
    ("Muzzle up or down", "Cañón arriba, abajo"),
    ("Tilts it up from your hand. The bullets go where the weapon points.",
        "La levanta desde tu mano. Las balas van a donde apunta el arma."),
    ("Muzzle to a side", "Cañón a un lado"),
    ("Rolled to a side", "Ladeada"),
    ("Leans its top to a side. More is to the right.", "Inclina la parte de arriba a un lado. Más es hacia la derecha."),
    ("Back to normal", "Como estaba"),
    ("This weapon sits in your hand as it did at first.", "Deja esta arma en tu mano como al principio."),
    ("Take a weapon in your hand first.", "Primero coge un arma con la mano."),

    // Exit game.
    ("Exit game", "Salir del juego"),
    ("Closes the game as it is: save first. Press A, then A again.",
        "Cierra el juego tal como está: guarda antes. Pulsa A, y A otra vez."),
    ("press again", "pulsa otra vez"),
    ("VR: closing the game", "VR: cerrando el juego"),
    ("VR: the headset host cannot close the game", "VR: el host de las gafas no puede cerrar el juego"),

    // What a row or the description says by itself.
    ("not calibrated ›", "sin calibrar ›"),
    ("measuring…", "midiendo…"),
    ("no host", "sin host"),
    ("The headset host (vivr_host.dll) is not loaded.", "El host de las gafas (vivr_host.dll) no está cargado."),

    // Messages on the game's screen.
    ("VR: no room to keep another weapon", "VR: no cabe el ajuste de otra arma"),
    ("VR: the menu can't be shown (see vivr.log)", "VR: no se puede mostrar el menú (mira vivr.log)"),
    ("VR: the headset setting could not be saved", "VR: no se ha podido guardar el ajuste de las gafas"),
    ("VR: recentered", "VR: recentrado"),
    ("VR: busy, press again", "VR: ocupado, pulsa otra vez"),
    ("VR: calibrating. Stand straight with your arms out to the sides (4 s)",
        "VR: calibrando. Ponte recto con los brazos en cruz (4 s)"),
    ("VR: calibration failed. Stand straight, arms out to the sides, and try again",
        "VR: calibración fallida. Ponte recto con los brazos en cruz y repite"),
    ("VR: aim dot ON", "VR: punto de impacto encendido"),
    ("VR: aim dot OFF", "VR: punto de impacto apagado"),
    ("VR: OFF", "VR: apagada"),
    ("VR: turning off, press again in a moment", "VR: apagándose, pulsa otra vez en un momento"),
    ("VR: not possible during a cutscene", "VR: no se puede durante una escena"),
    ("VR: wait until you respawn", "VR: espera a reaparecer"),
    ("VR: another camera is active (scene or shop). If there is none, press Numpad0 again to force VR on",
        "VR: hay otra cámara activa (escena o tienda). Si no hay ninguna, pulsa Num 0 otra vez para forzar la VR"),
    ("VR: ON (headset found). Numpad5 = recenter", "VR: encendida (gafas encontradas). Num 5 = recentrar"),
    ("VR: ON without headset. Ctrl+Numpad5 = simulated head", "VR: encendida sin gafas. Ctrl+Num 5 = cabeza simulada"),
];

#[cfg(test)]
pub(crate) fn of(english: &str) -> Option<&'static str> {
    spanish(english)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_text_is_there_once_and_fits_what_shows_it() {
        for (i, (e, s)) in TEXTS.iter().enumerate() {
            assert!(
                TEXTS[i + 1..].iter().all(|(other, _)| other != e),
                "twice: {e}"
            );
            // The rows go to the movie split by tabs and line ends; the game's box takes 250 bytes.
            assert!(!s.is_empty() && !s.contains(['\t', '\n']), "{e}");
            assert!(!e.starts_with("VR: ") || s.len() < 250, "{e}");
        }
    }

    #[test]
    fn english_unless_spanish_is_chosen() {
        // (Only `spanish`, not the switch: other tests run at the same time and read it.)
        assert_eq!(spanish("Weapons"), Some("Armas"));
        assert_eq!(spanish("never written"), None);
        assert_eq!(t("Weapons"), "Weapons");
    }
}
