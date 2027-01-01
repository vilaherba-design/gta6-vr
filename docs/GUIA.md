# Guía para jugar a GTA VI en VR

*[English](GUIDE.md)*

Cómo activar la VR, ajustarla y jugar con el mod. Para instalarlo, mira el
[README](https://github.com/vilaherba-design/gta6-vr#install-players) (en inglés).

**Esta guía es de la versión 0.9.210, la última publicada.** En la siguiente cambian algunos controles:
mira [Lo que viene](#lo-que-viene).

<img src="guide/es/start.svg" alt="Cuatro pasos: conecta las gafas, abre el juego con GTA6-VR.exe, activa la VR con Num 0 y recentra con Num 5" width="900">

## Antes de empezar

- **Ajustes de VODKA o larp (F10):** generación de fotogramas **apagada** y HDR **apagado**. Con la generación de fotogramas la imagen tiembla. En VODKA y vodka-continued el mod ya abre el juego sin HDR, sin cambiar tu ajuste.
- **Gafas:** abre Virtual Desktop en el PC y conecta las Quest 3 **antes** de abrir el juego.
- **Teclado:** Bloq Num **encendido**. Las teclas del mod están en el teclado numérico.
- **Ropa:** de momento se ve mejor una camiseta de manga corta.

## El lanzador (VODKA)

`GTA6-VR.exe` abre el juego con lo que necesita la VR, sin cambiar nada en VODKA salvo el DLSS 5 (abajo). Vale para `vodka.exe` y para `vodka-continued.exe`. Sale en español si tu Windows está en español.

- **Verde, amarillo, rojo:** listo, se puede jugar pero falta algo, o hay algo que arreglar antes.
- **Perfil:** «Máximo detalle» deja la imagen como la tengas; «Fluido (más fps)» hace que esa partida en VR se dibuje a 2880x1920 en vez de a 3840x2160. Son unos fotogramas más por segundo a cambio de un poco menos de definición en las hojas y lo lejano. No cambia tu juego sin gafas.
- **3D normal:** una imagen para los dos ojos, con la profundidad calculada a partir de ella.
- **3D de ojos alternos (experimental):** el juego dibuja un ojo cada vez y la profundidad es más real. Va más fluido con el complemento de PureDark, que se descarga desde el propio lanzador.
- **DLSS 5:** si lo tienes encendido en VODKA, el lanzador lo apaga solo para esa partida en VR. Vuelve a encender el ajuste en cuanto el juego lo ha leído, y si algo se cierra de golpe antes, lo hace al abrir otra vez el lanzador. Para dejarlo encendido también en VR, pon `"dlss5": true` en `gta6-vr.json` con el lanzador cerrado.

### Los ajustes en el lanzador

En la lista de la izquierda hay una página para cada parte del mod: Imagen, HUD y radar, Mandos, Cuerpo y vista, Armas, Mundo y vehículos, y Avanzado. También puedes escribir una palabra en **Buscar un ajuste**.

- **Se guardan solos**, en los mismos archivos que usa el menú VR del juego: los dos enseñan los mismos valores.
- **La flecha junto a un ajuste** vuelve al valor que trae el mod. **Restablecer esta página** lo hace con toda la página, menos tu altura y el largo del brazo. **Deshacer**, abajo, quita el último cambio.
- **Con el juego abierto**, los de imagen y HUD cambian al momento. Los que el juego solo lee al arrancar quedan bloqueados hasta que lo cierres.
- La primera vez que cambia un archivo, guarda una copia como `<archivo>.antes-launcher`.

## Activar la VR

1. Abre el juego. Primero lo verás en una pantalla plana grande.
2. Cuando ya puedas moverte (sin menús ni escenas), pulsa **Num 0**. Desde ese momento la vista es tu cabeza.
3. Ponte como vayas a jugar, mira al frente y pulsa **Num 5** para recentrar.
4. La primera vez, calibra tu cuerpo: menú VR > **Body** > **Calibrate**.

<img src="guide/es/calibrate.svg" alt="Calibrar: de pie con los brazos en cruz, pulsa A y quédate quieto 4 segundos" width="900">

En las escenas estás dentro, en 3D: las ves desde donde se graban, miras alrededor con la cabeza y cada plano nuevo empieza delante de ti. Si las prefieres en la pantalla plana, apaga **Picture** > **Scenes in 3D**. En las llamadas y tiendas se vuelve solo a la pantalla plana, y después regresa la VR.

## Los mandos a pie

<img src="guide/es/controllers.svg" alt="Qué hace a pie cada botón de los dos mandos de Quest" width="900">

<img src="guide/es/combos.svg" alt="Combinaciones de botones: menú VR, cruceta, teléfono, mapa, rueda de armas, cubrirse, agarrar a alguien y pestañas" width="900">

- Caminas hacia donde miras. De lado y hacia atrás andas sin girarte.
- El giro puede ser suave o a saltos: menú VR > **Controllers** > **Turn**.
- **Media vuelta:** tira del stick derecho hacia atrás y miras justo a tu espalda. Se apaga en menú VR > **Controllers** > **Look back**.
- **B** es el tiempo bala. Ningún botón te agacha: agáchate de verdad.
- **Cruceta:** se inclina el mismo stick derecho que aprietas. Con el izquierdo sigues andando.
- **Marcadores:** con el stick derecho apretado, un toque hacia abajo enseña el radar. Mantenido hacia abajo salen los marcadores del juego, cada uno encima de su sitio: mira uno para ver sus datos, fija el destino con el gatillo derecho o ábrelo en el mapa con el botón de menú.
- **Rueda de armas:** mantén cerrado el agarre izquierdo y señala lo que quieras con el stick derecho. En el cinturón el agarre coge un cargador, y en el lado izquierdo del pecho saca comida si subes la mano hacia la boca nada más cerrarlo. El agarre derecho cambia entre armas y artículos. Al abrir la mano izquierda te lo quedas. La rueda se abre sobre la vista en 3D, en el panel del juego; si prefieres verla en pantalla plana, apaga **Weapon wheel in 3D** en menú VR > **Controllers**.
- **Agarrar a alguien:** sin arma y con la persona delante. Suelta los dos botones para dejarla ir.

**Lo que hace el juego con cada botón**, a pie:

| Para | Haz esto |
|---|---|
| Correr | Aprieta el stick izquierdo |
| Saltar o trepar | **A** |
| Subir a un vehículo o usar algo | **Y** |
| Golpear | Da el golpe con el brazo (mira [Armas](#armas)), o **X** con las manos vacías |
| Bloquear o esquivar en una pelea | **A** |
| Zoom al apuntar | Aprieta el stick derecho |
| Cambiar la radio | Stick derecho apretado e inclinado a la izquierda. Mantenido, el menú de la radio |
| Detonar un explosivo que has puesto | Stick derecho apretado e inclinado a la derecha |
| Abrir el menú de compañeros | Lo mismo, mantenido |

## Armas

<img src="guide/es/holsters.svg" alt="Dónde están las armas: largas en los hombros, pistolas en las caderas, el resto en el pecho" width="900">

- **Sacar un arma:** lleva la mano a su sitio y, cuando vibre, aprieta el agarre.
- **Guardarla:** llévala a su sitio, o a uno vacío, y aprieta el agarre.
- **Punto de mira:** Ctrl + Num 0 enseña un punto donde dará la bala.

<img src="guide/es/two-hands.svg" alt="Sujetar un arma con las dos manos" width="900">

<img src="guide/two-hands-photo.jpg" alt="Una pistola sujeta con las dos manos en el juego" width="640">

<img src="guide/es/reload.svg" alt="Recargar a mano" width="900">

Baja la mano izquierda al cinturón y **cierra el agarre** para coger un cargador. Mantenlo cerrado y llévalo al arma. Si abres la mano por el camino, lo sueltas.

Un anillo te enseña dónde ir: ámbar es «ve ahí» y verde es «ya estás» (menú VR > **Game** > **Guide lights**). A pie el juego ya no recarga por ti. Si lo prefieres como antes, apaga menú VR > **Weapons** > **Reloading** > **Reload only by hand**. En un vehículo recarga el juego.

**Cada arma a su manera** (todo se puede apagar en menú VR > **Weapons** > **Reloading**):

- El cargador vacío cae solo. Para soltar uno a medias, pulsa **X** (mando izquierdo) y coge otro del cinturón.
- **Pistola** cargada desde vacía: tira de la corredera hacia atrás con la mano izquierda.
- **Fusil o subfusil** cargado desde vacío: tira de su palanca hacia atrás con la mano izquierda.
- **Escopeta de bombeo:** después de cada tiro, lleva la bomba atrás y adelante con la mano izquierda.
- **Escopetas y revólveres:** los cartuchos entran de uno en uno.
- **Escopeta de dos cañones:** con la mano izquierda en los cañones, cierra el agarre y tira rápido hacia abajo para abrirla. Mete los cartuchos con ella abierta y sube los cañones desde abajo para cerrarla. Abierta no dispara. **X** también la abre y la cierra.

**Puñetazos:** a pie y con las manos vacías, mantén un gatillo para cerrar esa mano y da el golpe rápido. Se apaga añadiendo `fists = false` en `vivr.toml`. El gatillo izquierdo solo sigue sirviendo para hablar, registrar y fijar a alguien.

**Cuchillos y bates:** mantén el gatillo derecho y da el golpe moviendo rápido el brazo. Se apaga en menú VR > **Weapons** > **Knives and bats**, y entonces ataca el gatillo.

**Si un arma queda mal en tu mano:** cógela, abre el menú y entra en **Weapons** > **Weapon in hand**. Puedes moverla, girarla e inclinarla, y ves cómo cambia. Cada arma guarda lo suyo, también al cerrar el juego. **Back to normal** la deja como estaba.

**Culata virtual:** un arma larga sujeta con las dos manos tiembla menos, como con la culata en el hombro. En menú VR > **Weapons** > **Virtual stock** eliges cuánto (de fábrica, **Medium**) o la apagas.

**Balas rectas:** las balas van justo a donde apunta el arma, sin dispersión. En menú VR > **Weapons** > **Straight bullets**, **Not shotguns** deja abrirse los perdigones de las escopetas y **Off** deja todo como en el juego.

**Mira telescópica:** con un rifle de francotirador, llévalo al ojo y mira a lo largo de él. Verás por la mira, y la bala va a donde está la cruz. Baja el rifle para salir. El aumento va de 2 a 10 en menú VR > **Weapons** > **Scope zoom**, y se apaga en **Rifle scope**.

## Lanzar y coger cosas

<img src="guide/es/throw.svg" alt="Lanzar con el brazo" width="900">

Si sueltas el gatillo con la mano quieta, el juego lanza como siempre.

<img src="guide/es/pick-up.svg" alt="Coger cosas" width="900">

## Puertas

Pon la mano vacía en la puerta, cierra el agarre cuando vibre el mando y tira o empuja: la puerta sigue a tu mano. También puedes empujarla con la mano abierta. Las cerradas con llave no se abren. Se apaga en menú VR > **Game** > **Doors by hand**.

## En coche y en moto

<img src="guide/es/car.svg" alt="Qué hacen los mandos de Quest en coche" width="900">

<img src="guide/car-photo.jpg" alt="La vista desde el asiento del conductor" width="640">

- Para subir y bajar se usa el botón de siempre del juego.
- **Volante con las manos:** pon las manos donde está el volante y cierra los agarres. Gíralas como si giraras el volante. Con una basta, y puedes ir cambiando de mano: mientras una lo sujete, el volante sigue girado. Al soltarlo con las dos vuelves a girar con el stick izquierdo. Se apaga en menú VR > **Controllers** > **Steer by hand**.
- **El agarre izquierdo** coge el volante si esa mano está en el volante, y la pistola en cualquier otro sitio, por ejemplo junto a la ventanilla o levantada para apuntar. La pistola se queda en la mano al soltar el agarre, y se guarda cuando esa mano coge el volante, si sueltas el agarre con la mano en el regazo o tras unos 15 a 20 segundos sin usarla (`veh_gun_stays = false` en `vivr.toml`: nada más soltar). Con esa mano en el volante, su gatillo no dispara. Si quieres el agarre izquierdo solo para la pistola: menú VR > **Controllers** > **Both hands on wheel**. En moto y en barco solo gira la mano derecha.
- Con una mano en el volante el stick es para acelerar y frenar; solo gira si lo empujas bien hacia un lado.
- **Mirar atrás:** mantén el stick derecho hacia atrás y ves lo que tienes detrás; al soltarlo vuelves a mirar al frente. Con el agarre izquierdo cerrado en la pistola no, porque entonces ese stick conduce.
- **En moto:** echa el cuerpo hacia atrás para levantar la rueda de delante.

Los demás botones, en cualquier vehículo de tierra o agua:

| Botón | Qué hace |
|---|---|
| Y | Bajar |
| A | Freno de mano, como el gatillo derecho |
| B | Luces; mantenido, agacharse |
| X | Golpear; en coche, abre la puerta de golpe |
| Apretar el stick izquierdo | Bocina, o nitro si lo lleva |
| Stick derecho apretado e inclinado a la izquierda o a la derecha | Intermitentes |
| Lo mismo, mantenido a la izquierda | Menú del vehículo |
| Lo mismo, mantenido a la derecha | Menú de compañeros |
| Stick derecho apretado e inclinado hacia abajo | Un toque, el radar; mantenido, los marcadores |

## En el aire

<img src="guide/es/aircraft.svg" alt="Qué hacen los mandos en avión o helicóptero" width="900">

**Tren de aterrizaje:** aprieta el stick izquierdo. **Mirar atrás:** mantén el stick derecho hacia atrás.

**Disparar** solo se puede desde aeronaves armadas, y empiezan sin arma elegida. Aprieta el stick derecho, cierra el agarre izquierdo, señala un arma con el stick derecho y abre la mano. Se dispara con el agarre derecho.

<img src="guide/es/parachute.svg" alt="Qué hacen los mandos con el paracaídas" width="900">

Para disparar con el paracaídas abierto, mantén el gatillo izquierdo y aprieta el agarre derecho: una bala por apretón. La vista gira contigo. Se cambia en menú VR > **Game** > **Turn with the chute**.

## Escaleras

<img src="guide/es/ladder.svg" alt="Subir una escalera" width="900">

## Teléfono, comida y agua

- **Teléfono:** aprieta el stick derecho e inclínalo hacia arriba. Después te mueves con el stick derecho, **A** elige y **B** vuelve atrás.
- **Comer, beber y bucear:** agarre derecho, solo cuando el juego lo permite.
- **Comida del pecho:** se enciende y se apaga en menú VR > **Game** > **Food from chest**. Cierra el agarre izquierdo en el lado izquierdo del pecho y sube la mano a la boca sin parar: la comida sale en la mano, el mando vibra y al llegar a la boca recuperas vida. Si dejas la mano quieta con el agarre cerrado, se abre la rueda de armas. Si la sueltas antes, vuelve a la bolsa.
- **Radar en la muñeca:** se enciende y se apaga en menú VR > **HUD** > **Radar on wrist**. Mira el dorso de tu muñeca izquierda, como un reloj, y verás el radar y la munición.

## Tu cuerpo en la habitación

<img src="guide/es/body.svg" alt="Tu cuerpo en la habitación" width="900">

## Teclado

<img src="guide/es/keyboard.svg" alt="Teclas del teclado" width="900">

Las demás combinaciones de Ctrl o Mayús con el teclado numérico son pruebas de desarrollo: mejor no tocarlas mientras juegas.

## El menú VR

Se abre apretando los **dos sticks** o con **Ctrl + Alt + M**. El stick izquierdo se mueve por el menú y cambia los valores, **A** elige y **B** vuelve. Los cambios se guardan solos. El menú está en inglés:

| Página | Qué se ajusta |
|---|---|
| VR on | Activar o apagar la VR |
| Recenter | Recentrar la vista, como Num 5 |
| Picture | Campo de visión, tamaño de imagen, 3D y pantalla plana |
| HUD | Tamaño de este menú, panel del HUD, radar en la muñeca, ocultar la cruz de apuntar y brillo |
| Controllers | Vibración (y propia de cada arma), zona muerta, tipo de giro, mirar atrás, volante con la mano, rueda de armas en 3D, coger cosas y lanzar |
| Game | Imagen nítida, giro del cuerpo, pasos laterales, comida del pecho, inclinarse en la moto, giro con el paracaídas, puertas con la mano y anillos de ayuda |
| Body | Calibrar, altura, largo de brazos, jugar sentado y trepar con las manos |
| Weapons | Culata virtual, mira telescópica y su aumento, punto de mira, retroceso, balas rectas, cuchillos y bates |
| Weapons > Reloading | Todo lo de recargar: cargador, corredera, palanca, bomba, cartuchos de uno en uno y abrir los cañones |
| Weapons > Holding them | Dos manos, dedos según el arma y arma larga a la espalda |
| Weapons > Weapon in hand | Cómo queda en tu mano el arma que llevas |

## Cerrar el juego

1. Guarda la partida. El botón de menú del mando izquierdo abre el menú de pausa del juego.
2. Cierra la ventana del juego en el PC. No hace falta que te quites las gafas: Virtual Desktop te enseña el escritorio.

## Archivos de ajustes

Están en la carpeta de mods, junto a los DLL, y el menú y el lanzador los escriben por ti: `vivr_host.toml` (imagen, HUD y mandos), `vivr.toml` (cámara, cuerpo y armas) y `vivr_hud.toml` (HUD).

## Si algo va mal

| Problema | Prueba esto |
|---|---|
| No se ve nada en las gafas | Conecta Virtual Desktop antes de abrir el juego |
| Los mandos no hacen nada | Abre el juego con `GTA6-VR.exe` o con `play_vr_vodka.cmd` |
| La imagen tiembla o se ve doble | Apaga la generación de fotogramas (F10) |
| Todo parece demasiado grande | Menú > Picture: activa 3D depth (necesita DLSS) |
| Las manos no te cuadran | Menú > Body > Calibrate, y luego Arm length |
| La vista mira hacia otro lado | Num 5 |
| Te mareas | Menú > Controllers > Turn: giro a saltos |
| Los colores se ven grises o el HUD parpadea | Actualiza a la 0.9.209 o posterior, que quita el HDR. A mano, apaga el HDR en VODKA o larp (F10) |
| El juego se cierra al arrancar | A veces pasa también sin mods: ábrelo otra vez |

Si el juego se cierra, manda `vivr_host.log` y `vivr.log` en un [aviso de fallo](https://github.com/vilaherba-design/gta6-vr/issues/new/choose).

## Lo que viene

Aún no está publicada: **nada de esto está en la 0.9.210**, y algo puede cambiar antes de que salga. Se ha probado en el juego con unas gafas simuladas, y casi nada con unas de verdad.

**Controles más fáciles.** Los de ahora siguen valiendo, menos dos: el del mapa, y que apretar el stick derecho solo es el zoom (R3) mientras apuntas.

| Para | En la 0.9.210 | En la próxima versión |
|---|---|---|
| Sacar el móvil | Stick derecho apretado e inclinado hacia arriba | Empuja el stick derecho hacia arriba, sin apretarlo, y suéltalo |
| Ver el radar | Stick derecho apretado e inclinado hacia abajo | Aprieta el stick derecho y suéltalo |
| Ver los marcadores | Lo mismo, mantenido | Mantén apretado el stick derecho. Con los agarres pasas de un marcador a otro |
| Cubrirte o salir de la cobertura | Stick derecho apretado + agarre derecho | Mantén **B** |
| Tiempo bala | **B** | Un toque de **B**: empieza al soltarlo |
| Abrir el mapa | Stick derecho apretado + botón de menú | Solo desde la pausa: botón de menú y **A** en el mapa |

**Además**

- **Salir del juego** en el menú VR: guarda antes y pulsa **A** dos veces.
- **El menú VR en español** si tu Windows está en español.
- **Tiendas, llamadas** y las demás cámaras del juego en 3D, como las escenas.
- **Tus propias manos en el coche:** están donde tus mandos, y la que coge el volante gira con él. Empuja el centro del volante con la mano abierta y suena el claxon.
- **Puñetazos de verdad:** el puño daña a quien toca, la mano abierta empuja y los dos puños ante la cara paran golpes.
- **Más cosas que agarrar:** arrastra a quien esté sin sentido o coge cosas pequeñas de las estanterías de las tiendas.

## Fallos conocidos

- Las granadas cegadoras están sin probar.
- Al mirar recto hacia abajo agachado, aún se puede cortar una esquina de la manga.
- Casi todo lo nuevo desde la 0.9.175 solo se ha probado con unas gafas simuladas.
- Arreglado en la próxima versión: al darte la vuelta a pie puede verse un momento el interior de la camiseta, al fundirse la imagen a negro puede quedar un rectángulo oscuro en el centro, y tras una caída el arma puede quedarse en el aire sin mano.
- En coche, el juego a veces quita una mano del volante aunque la tuya lo esté sujetando. El coche gira bien igualmente. También cambia en la próxima versión.
