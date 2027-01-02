# Guía para jugar a GTA VI en VR

*[English](GUIDE.md)*

Cómo activar la VR, ajustarla y jugar con el mod. Para instalarlo, mira el
[README](https://github.com/vilaherba-design/gta6-vr#install-players) (en inglés).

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
- **Iconos Quest** (apagado al principio): los avisos del propio juego enseñan los botones de tus mandos, y cambian según vayas a pie, conduciendo, volando o nadando. No cambia nada en el juego ni en VODKA. Se aplica la próxima vez que pulses Jugar.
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
4. La primera vez, calibra tu cuerpo: menú VR > **Cuerpo** > **Calibrar**.

<img src="guide/es/calibrate.svg" alt="Calibrar: de pie con los brazos en cruz, pulsa A y quédate quieto 4 segundos" width="900">

En las escenas estás dentro, en 3D: las ves desde donde se graban, miras alrededor con la cabeza y cada plano nuevo empieza delante de ti. Si las prefieres en la pantalla plana, apaga **Imagen** > **Escenas en 3D**. Las tiendas, las llamadas y las demás cámaras del juego se ven igual; para tenerlas en la pantalla plana, apaga «Tiendas y llamadas en 3D» en el lanzador. Los zooms y la cámara del móvil siguen en la pantalla plana, y después regresa la VR. En la lista de una tienda (la armería, por ejemplo), lo que eliges cuelga delante de ti: el stick izquierdo recorre la lista, el derecho gira el objeto y B, mantenido, la cierra.

## Los mandos a pie

<img src="guide/es/controllers.svg" alt="Qué hace a pie cada botón de los dos mandos de Quest" width="900">

<img src="guide/es/combos.svg" alt="Combinaciones de botones: menú VR, cruceta, teléfono, radar y marcadores, rueda de armas, cubrirse, agarrar a alguien y pestañas" width="900">

- Caminas hacia donde miras. De lado y hacia atrás andas sin girarte.
- El giro puede ser suave o a saltos: menú VR > **Mandos** > **Giro**.
- **Media vuelta:** tira del stick derecho hacia atrás y miras justo a tu espalda. Se apaga en menú VR > **Mandos** > **Mirar atrás**.
- **B:** un toque es el tiempo bala, al soltarlo. Mantenido, te cubres o dejas de cubrirte. El tiempo bala también salta si aprietas los dos sticks un momento y los sueltas, como enseña el aviso del juego; si los mantienes medio segundo, se abre el menú VR. Ningún botón te agacha: agáchate de verdad.
- **Cruceta:** se inclina el mismo stick derecho que aprietas (izquierda, la radio; derecha, los compañeros). Con el izquierdo sigues andando.
- **Radar y marcadores:** aprieta el stick derecho y sale el radar. Si lo mantienes apretado salen los marcadores del juego, cada uno encima de su sitio: mira uno para ver sus datos, fija el destino con el gatillo derecho y pasa de uno a otro con los agarres.
- **Mapa:** se abre solo desde el menú de pausa. Aprieta el botón de menú (mano izquierda) y pulsa **A** en el mapa.
- **Los controles de antes** siguen valiendo: el stick derecho apretado e inclinado arriba (móvil) o abajo (radar), o con el agarre derecho (cubrirse). Si prefieres solo esos, apaga **Controles fáciles** en la página Mandos del lanzador.
- **Arma del suelo:** acércate y, cuando salga el aviso con la L, da un toque corto al agarre izquierdo con esa mano libre y lejos del cinturón (ahí coge un cargador). Si lo mantienes, se abre la rueda de armas.
- **Rueda de armas:** mantén cerrado el agarre izquierdo y señala lo que quieras con el stick derecho. En el cinturón el agarre coge un cargador, y en el lado izquierdo del pecho saca comida si subes la mano hacia la boca nada más cerrarlo. El agarre derecho cambia entre armas y artículos. Al abrir la mano izquierda te lo quedas. La rueda se abre sobre la vista en 3D, en el panel del juego; si prefieres verla en pantalla plana, apaga **Rueda de armas 3D** en menú VR > **Mandos**.
- **Agarrar a alguien:** sin arma y con la persona delante. Suelta los dos botones para dejarla ir.

**Lo que hace el juego con cada botón**, a pie:

| Para | Haz esto |
|---|---|
| Correr | Aprieta el stick izquierdo |
| Saltar o trepar | **A** |
| Subir a un vehículo o usar algo | **Y** |
| Golpear | Da el golpe con el brazo (mira [Armas](#armas)), o **X** con las manos vacías |
| Bloquear o esquivar en una pelea | **A**, o los dos puños ante la cara |
| Zoom al apuntar | Aprieta el stick derecho |
| Cambiar la radio | En un vehículo, stick derecho apretado e inclinado a la izquierda hasta que salga el menú de la radio, y suéltalo: se queda abierto. Inclina el stick o aprieta los agarres para cambiar de emisora (si llevas el volante con la mano, solo el stick); **A** y **B** hacen lo que dice el menú. Se cierra solo a los 5 segundos sin tocar nada, o al momento si vuelves a apretar el stick. Un toque corto es el intermitente |
| Detonar un explosivo que has puesto | Stick derecho apretado e inclinado a la derecha |
| Abrir el menú de compañeros | Lo mismo, mantenido |

## Armas

<img src="guide/es/holsters.svg" alt="Dónde están las armas: largas en los hombros, pistolas en las caderas, el resto en el pecho" width="900">

- **Sacar un arma:** lleva la mano a su sitio y, cuando vibre, aprieta el agarre.
- **Guardarla:** llévala a su sitio, o a uno vacío, y aprieta el agarre.
- **Punto de impacto:** Ctrl + Num 0 enseña un punto donde dará la bala.

<img src="guide/es/two-hands.svg" alt="Sujetar un arma con las dos manos" width="900">

<img src="guide/two-hands-photo.jpg" alt="Una pistola sujeta con las dos manos en el juego" width="640">

<img src="guide/es/reload.svg" alt="Recargar a mano" width="900">

Baja la mano izquierda al cinturón y **cierra el agarre** para coger un cargador. Mantenlo cerrado y llévalo al arma. Si abres la mano por el camino, lo sueltas.

Un anillo te enseña dónde ir: ámbar es «ve ahí» y verde es «ya estás» (menú VR > **Juego** > **Luces de ayuda**). A pie el juego ya no recarga por ti. Si lo prefieres como antes, apaga menú VR > **Armas** > **Recargar** > **Recargar solo a mano**. En un vehículo recarga el juego.

**Cada arma a su manera** (todo se puede apagar en menú VR > **Armas** > **Recargar**):

- El cargador vacío cae solo. Para soltar uno a medias, pulsa **X** (mando izquierdo) y coge otro del cinturón.
- **Pistola** cargada desde vacía: tira de la corredera hacia atrás con la mano izquierda.
- **Fusil o subfusil** cargado desde vacío: tira de su palanca hacia atrás con la mano izquierda.
- **Escopeta de bombeo:** después de cada tiro, lleva la bomba atrás y adelante con la mano izquierda.
- **Escopetas y revólveres:** los cartuchos entran de uno en uno.
- **Escopeta de dos cañones:** con la mano izquierda en los cañones, cierra el agarre y tira rápido hacia abajo para abrirla. Mete los cartuchos con ella abierta y sube los cañones desde abajo para cerrarla. Abierta no dispara. **X** también la abre y la cierra.

**Puñetazos:** a pie y con las manos vacías, mantén un gatillo para cerrar esa mano y da el golpe rápido. Se apagan añadiendo `fists = false` en `vivr.toml`. El gatillo izquierdo solo sigue sirviendo para hablar, registrar y fijar a alguien.

**Puñetazos de verdad** (en pruebas): el puño daña a quien toca y donde lo toca, y la mano abierta empuja. Los dos puños ante la cara paran casi todo un golpe. Se apagan en menú VR > **En pruebas** > **Puñetazos de verdad**, y entonces el golpe rápido es el puñetazo del propio juego.

**Saltar y caer:** el arma sigue en tu mano en el aire, y dispara. Se apaga en menú VR > **Armas** > **Disparar al saltar**.

**Cuchillos y bates:** mantén el gatillo derecho y da el golpe moviendo rápido el brazo. Se apaga en menú VR > **Armas** > **Cuchillos y bates**, y entonces ataca el gatillo.

**Si un arma queda mal en tu mano:** cógela, abre el menú y entra en **Armas** > **Arma en la mano**. Puedes moverla, girarla e inclinarla, y ves cómo cambia. Cada arma guarda lo suyo, también al cerrar el juego. **Como estaba** la deja como al principio.

**Culata virtual:** un arma larga sujeta con las dos manos tiembla menos, como con la culata en el hombro. En menú VR > **Armas** > **Culata virtual** eliges cuánto (de fábrica, **Media**) o la apagas.

**Balas rectas:** las balas van justo a donde apunta el arma, sin dispersión. En menú VR > **Armas** > **Balas rectas**, **Menos escopetas** deja abrirse los perdigones de las escopetas y **No** deja todo como en el juego.

**Mira telescópica:** con un rifle de francotirador, llévalo al ojo y mira a lo largo de él. Verás por la mira, y la bala va a donde está la cruz. Baja el rifle para salir. El aumento va de 2 a 10 en menú VR > **Armas** > **Aumento de la mira**, y se apaga en **Mira telescópica**.

**Prismáticos:** acércalos a los ojos, o mantén el gatillo izquierdo, y miras por ellos hacia donde apunta tu cabeza. La palanca derecha arriba o abajo cambia el aumento, de 2 a 10.

**Linterna:** el gatillo izquierdo la levanta, y el derecho es el del juego.

**Caña de pescar:** mantén el gatillo izquierdo para sacarla hacia delante; mantén el derecho y suéltalo para lanzar. Luego gira despacio la palanca derecha en círculos para mover el señuelo, aprieta el gatillo derecho para enganchar el pez, pelea con la palanca izquierda y gira rápido la derecha para recoger. **B** corta el sedal. Con el sedal fuera la palanca derecha no gira la vista: pulsa **B** o aléjate andando para recuperarla.

Las tres se apagan en menú VR > **Armas** > **Sujetarlas** > **Útiles en la mano**.

**Pistola ganzúa y otros minijuegos:** con las manos vacías, el gatillo derecho cierra el puño. Púlsalo varias veces sin mover la mano y pasa a ser del juego (la primera pulsación se pierde; dos si hay alguien al lado). B y el agarre derecho también, hasta unos segundos después de parar, y la palanca derecha un momento. Con los puñetazos reales puestos y nadie cerca, mantenerlo hace lo mismo. La varilla de los coches, las cajas fuertes y los taladros se reconocen solos: los gatillos, B y el agarre derecho son suyos desde el principio, y también la palanca derecha donde se use, que entonces no te gira la vista. Todo se apaga en menú VR > **Armas** > **Sujetarlas** > **Gatillo minijuegos**.

## Lanzar y coger cosas

<img src="guide/es/throw.svg" alt="Lanzar con el brazo" width="900">

Si sueltas el gatillo con la mano quieta, el juego lanza como siempre. También puedes llevar la granada con el agarre cerrado, dar impulso y abrir la mano. Vale también para las bombas lapa.

<img src="guide/es/pick-up.svg" alt="Coger cosas" width="900">

- **Cosas de las tiendas** (en pruebas): las manos cogen también lo pequeño de las estanterías, y cae lo que tenía encima. Menú VR > **En pruebas** > **Coger de estantes**.
- **Alguien sin sentido** (en pruebas): cierra el agarre sobre esa persona con la mano vacía para arrastrarla; suéltala con impulso y sale lanzada. Menú VR > **En pruebas** > **Arrastrar a gente**.

## Puertas

Pon la mano vacía en la puerta, cierra el agarre cuando vibre el mando y tira o empuja: la puerta sigue a tu mano. También puedes empujarla con la mano abierta. Las cerradas con llave no se abren. Se apaga en menú VR > **Juego** > **Puertas con la mano**.

## En coche y en moto

<img src="guide/es/car.svg" alt="Qué hacen los mandos de Quest en coche" width="900">

<img src="guide/car-photo.jpg" alt="La vista desde el asiento del conductor" width="640">

- Para subir y bajar se usa el botón de siempre del juego.
- **Volante con las manos:** pon las manos donde está el volante y cierra los agarres. Gíralas como si giraras el volante. Con una basta, y puedes ir cambiando de mano: mientras una lo sujete, el volante sigue girado. Al soltarlo con las dos vuelves a girar con el stick izquierdo. Se apaga en menú VR > **Mandos** > **Volante con la mano**.
- **El agarre izquierdo** coge el volante si esa mano está en el volante, y la pistola en cualquier otro sitio, por ejemplo junto a la ventanilla o levantada para apuntar. La pistola se queda en la mano al soltar el agarre, y se guarda cuando esa mano coge el volante, si sueltas el agarre con la mano en el regazo o tras unos 15 a 20 segundos sin usarla (`veh_gun_stays = false` en `vivr.toml`: nada más soltar). Con esa mano en el volante, su gatillo no dispara. Si quieres el agarre izquierdo solo para la pistola: menú VR > **Mandos** > **Volante a dos manos**. En moto y en barco solo gira la mano derecha.
- **Tus propias manos:** dentro de un coche tus manos están donde tus mandos. La que coge el volante se queda sobre él y gira con él. Si conduces con el stick sin coger nada, las manos del personaje van en el volante. Para tener siempre esas, apaga «Tus manos en el coche» en el lanzador.
- **Claxon en el volante** (en pruebas): empuja el centro del volante con la mano abierta. Si el coche lleva nitro, salta el nitro. Menú VR > **En pruebas** > **Claxon en el volante**.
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
| Apretar el stick derecho | El radar; mantenido, los marcadores |
| Stick derecho hacia arriba | Móvil, al soltarlo; mantenido medio segundo, interactuar desde el vehículo. No mientras la mano izquierda sujeta la pistola |

## En el aire

<img src="guide/es/aircraft.svg" alt="Qué hacen los mandos en avión o helicóptero" width="900">

**Tren de aterrizaje:** aprieta el stick izquierdo. **Mirar atrás:** mantén el stick derecho hacia atrás.

**Disparar** solo se puede desde aeronaves armadas, y empiezan sin arma elegida. Aprieta el stick derecho, cierra el agarre izquierdo, señala un arma con el stick derecho y abre la mano. Se dispara con el agarre derecho.

<img src="guide/es/parachute.svg" alt="Qué hacen los mandos con el paracaídas" width="900">

Para disparar con el paracaídas abierto, mantén el gatillo izquierdo y aprieta el agarre derecho: una bala por apretón. La vista gira contigo. Se cambia en menú VR > **Juego** > **Girar en paracaídas**.

## Escaleras

<img src="guide/es/ladder.svg" alt="Subir una escalera" width="900">

## Teléfono, comida y agua

- **Teléfono:** empuja el stick derecho hacia arriba, sin apretarlo, y suéltalo. Después te mueves con el stick derecho, **A** elige y **B** vuelve atrás.
- **Comer, beber y bucear:** agarre derecho, solo cuando el juego lo permite.
- **Comida del pecho:** se enciende y se apaga en menú VR > **Juego** > **Comida del pecho**. Cierra el agarre izquierdo en el lado izquierdo del pecho y sube la mano a la boca sin parar: la comida sale en la mano, el mando vibra y al llegar a la boca recuperas vida. Si dejas la mano quieta con el agarre cerrado, se abre la rueda de armas. Si la sueltas antes, vuelve a la bolsa.
- **Radar en la muñeca:** se enciende y se apaga en menú VR > **HUD** > **Radar en la muñeca**. Mira el dorso de tu muñeca izquierda, como un reloj, y verás el radar y la munición.
- **Reloj en la muñeca:** está en esa misma muñeca, junto al radar. Enseña la hora del juego, tu vida en el anillo de fuera, tu chaleco en el anillo azul de dentro y, si te buscan, tus estrellas. Con cada estrella nueva parpadea en rojo y azul y el mando izquierdo vibra dos veces.
- **Solo en la muñeca:** lo que ya sale en la muñeca (radar, estrellas, balas y vida) no se repite en el panel. Siguen allí la energía, la concentración, el dinero, la brújula y los avisos. Con la rueda de armas abierta, o si las gafas dejan de ver el mando izquierdo, vuelve todo al panel.
- **Latido:** con un cuarto de vida o menos, los dos mandos laten como un corazón, más deprisa cuanto peor estás.
- **Balas junto al arma:** levanta el arma y mírala de lado, sin apuntar: junto a ella salen las balas del cargador y, más pequeñas, las que te quedan guardadas. En ámbar, pocas; en rojo, ninguna.
- **Subtítulos con quien habla:** lo que dice la gente sale escrito debajo de quien lo dice. Lo que dice tu personaje y las llamadas siguen en el panel.
- Todo esto se enciende y se apaga en menú VR > **HUD**.

## Tu cuerpo en la habitación

<img src="guide/es/body.svg" alt="Tu cuerpo en la habitación" width="900">

## Teclado

<img src="guide/es/keyboard.svg" alt="Teclas del teclado" width="900">

Las demás combinaciones de Ctrl o Mayús con el teclado numérico son pruebas de desarrollo: mejor no tocarlas mientras juegas.

## El menú VR

Se abre apretando los **dos sticks** o con **Ctrl + Alt + M**. El stick izquierdo se mueve por el menú y cambia los valores, **A** elige y **B** vuelve. Los cambios se guardan solos. El menú sale en español si tu Windows está en español, y si no, en inglés. Se elige en el lanzador, en **Idioma del menú VR**:

| Página | Qué se ajusta |
|---|---|
| VR encendida | Activar o apagar la VR |
| Recentrar | Recentrar la vista, como Num 5 |
| Imagen | Campo de visión, tamaño de imagen, 3D y pantalla plana |
| Imagen > Aspecto | Contraste, color, sombras y nitidez |
| HUD | Tamaño de este menú, panel del HUD, radar y reloj en la muñeca, solo en la muñeca, aviso de policía, latido, balas junto al arma, subtítulos con quien habla, ocultar la cruz de apuntar y brillo |
| Mandos | Vibración (y propia de cada arma), zona muerta, tipo de giro, mirar atrás, volante con la mano, rueda de armas en 3D, coger cosas y lanzar |
| Juego | Imagen nítida, giro del cuerpo, pasos laterales, comida del pecho, inclinarse en la moto, giro con el paracaídas, puertas con la mano y anillos de ayuda |
| Cuerpo | Calibrar, altura, largo de brazos, jugar sentado y trepar con las manos |
| Armas | Culata virtual, mira telescópica y su aumento, punto de impacto, retroceso, balas rectas, cuchillos y bates |
| Armas > Recargar | Todo lo de recargar: cargador, corredera, palanca, bomba, cartuchos de uno en uno y abrir los cañones |
| Armas > Sujetarlas | Dos manos, dedos según el arma, útiles en la mano y arma larga a la espalda |
| Armas > Arma en la mano | Cómo queda en tu mano el arma que llevas |
| En pruebas | Novedades aún sin confirmar. Vienen encendidas: puñetazos de verdad, arrastrar a gente, coger de estantes y claxon en el volante. Apagadas: lámparas fijas, manos a tamaño real, gente se tambalea y nadar con los brazos |
| Salir del juego | Cierra el juego sin quitarte las gafas: guarda antes y pulsa **A** dos veces |

## Cerrar el juego

1. Guarda la partida. El botón de menú del mando izquierdo abre el menú de pausa del juego.
2. Abre el menú VR (los dos sticks apretados), baja a **Salir del juego** y pulsa **A** y otra vez **A**. El juego se cierra tal como está, sin guardar.

También puedes cerrar la ventana del juego en el PC: Virtual Desktop te enseña el escritorio sin quitarte las gafas.

## Archivos de ajustes

Están en la carpeta de mods, junto a los DLL, y el menú y el lanzador los escriben por ti: `vivr_host.toml` (imagen, HUD y mandos), `vivr.toml` (cámara, cuerpo y armas) y `vivr_hud.toml` (HUD).

## Si algo va mal

| Problema | Prueba esto |
|---|---|
| No se ve nada en las gafas | Conecta Virtual Desktop antes de abrir el juego |
| Los mandos no hacen nada | Abre el juego con `GTA6-VR.exe` o con `play_vr_vodka.cmd` |
| La imagen tiembla o se ve doble | Apaga la generación de fotogramas (F10) |
| Todo parece demasiado grande | Menú VR > **Imagen**: activa **Relieve** (necesita DLSS) |
| Las manos no te cuadran | Menú VR > **Cuerpo** > **Calibrar**, y luego **Largo del brazo** |
| La vista mira hacia otro lado | Num 5 |
| Te mareas | Menú VR > **Mandos** > **Giro**: a saltos |
| Los colores se ven grises o el HUD parpadea | El HDR está encendido. Actualiza a la 0.9.209 o posterior, que lo quita, o apágalo en VODKA o larp (F10) |
| El juego se cierra al encender la VR (0.9.255 o anterior) | Escribe `postfx = false` justo debajo de la línea `[mod]` de `vivr.toml`, o apaga el desenfoque de movimiento del emulador (F10) antes de encender la VR. Las versiones nuevas no lo necesitan |
| El juego se cierra al arrancar | A veces pasa también sin mods: ábrelo otra vez |

Si el juego se cierra, manda `vivr_host.log` y `vivr.log` en un [aviso de fallo](https://github.com/vilaherba-design/gta6-vr/issues/new/choose).

## Fallos conocidos

- Las granadas cegadoras están sin probar.
- Al mirar recto hacia abajo agachado, aún se puede cortar una esquina de la manga.
- Casi todo lo nuevo desde la 0.9.175 solo se ha probado con unas gafas simuladas.
- Con el segundo ojo experimental (`own_other_eye`) encendido, al mover muy deprisa un rifle de francotirador junto a
  la cara puede asomar un instante una mancha negra pequeña.
- En un camión, las manos se apoyan en el volante en vez de cerrarse sobre él.
