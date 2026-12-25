# Guía para jugar a GTA VI en VR

*[English](GUIDE.md)*

Cómo activar la VR, ajustarla y jugar con el mod. Para instalarlo, mira el
[README](https://github.com/vilaherba-design/gta6-vr#install-players) (en inglés).

<img src="guide/es/start.svg" alt="Cuatro pasos: conecta las gafas, abre el juego con GTA6-VR.exe, activa la VR con Num 0 y recentra con Num 5" width="900">

## Antes de empezar

- **Ajustes de VODKA o larp (F10):** generación de fotogramas **apagada** y HDR **apagado**. Si no, la imagen tiembla.
- **Gafas:** abre Virtual Desktop en el PC y conecta las Quest 3 **antes** de abrir el juego.
- **Teclado:** Bloq Num **encendido**. Las teclas del mod están en el teclado numérico.
- **Ropa:** de momento se ve mejor una camiseta de manga corta.

## El lanzador (VODKA)

`GTA6-VR.exe` abre el juego con lo que necesita la VR, sin cambiar nada en VODKA. Sale en español si tu Windows está en español.

- **Verde, amarillo, rojo:** listo, se puede jugar pero falta algo, o hay algo que arreglar antes.
- **3D normal:** una imagen para los dos ojos, con la profundidad calculada a partir de ella.
- **3D de ojos alternos (experimental):** el juego dibuja un ojo cada vez y la profundidad es más real. Va más fluido con el complemento de PureDark, que se descarga desde el propio lanzador.

## Activar la VR

1. Abre el juego. Primero lo verás en una pantalla plana grande.
2. Cuando ya puedas moverte (sin menús ni escenas), pulsa **Num 0**. Desde ese momento la vista es tu cabeza.
3. Ponte como vayas a jugar, mira al frente y pulsa **Num 5** para recentrar.
4. La primera vez, calibra tu cuerpo: menú VR > **Body** > **Calibrate**.

<img src="guide/es/calibrate.svg" alt="Calibrar: de pie con los brazos en cruz, pulsa A y quédate quieto 4 segundos" width="900">

En las escenas, llamadas y tiendas se vuelve solo a la pantalla plana, y después regresa la VR.

## Los mandos a pie

<img src="guide/es/controllers.svg" alt="Qué hace a pie cada botón de los dos mandos de Quest" width="900">

<img src="guide/es/combos.svg" alt="Combinaciones: menú VR, cruceta, teléfono y mapa" width="900">

- Caminas hacia donde miras. De lado y hacia atrás andas sin girarte.
- El giro puede ser suave o a saltos: menú VR > **Controllers** > **Turn**.
- **B** es el tiempo bala. Para que sea agacharse, pon `b_bullet_time = false` en `vivr_host.toml`.

## Armas

<img src="guide/es/holsters.svg" alt="Dónde están las armas: largas en los hombros, pistolas en las caderas, el resto en el pecho" width="900">

- **Sacar un arma:** lleva la mano a su sitio y, cuando vibre, aprieta el agarre.
- **Guardarla:** llévala a su sitio, o a uno vacío, y aprieta el agarre.
- **Punto de mira:** Ctrl + Num 0 enseña un punto donde dará la bala.

<img src="guide/es/two-hands.svg" alt="Sujetar un arma con las dos manos" width="900">

<img src="guide/two-hands-photo.jpg" alt="Una pistola sujeta con las dos manos en el juego" width="640">

<img src="guide/es/reload.svg" alt="Recargar a mano" width="900">

Si quieres que el juego no recargue por ti, activa menú VR > **Weapons** > **Reload only by hand**.

## Lanzar y coger cosas

<img src="guide/es/throw.svg" alt="Lanzar con el brazo" width="900">

Si sueltas el gatillo con la mano quieta, el juego lanza como siempre.

<img src="guide/es/pick-up.svg" alt="Coger cosas" width="900">

## En coche

<img src="guide/es/car.svg" alt="Qué hacen los mandos de Quest en coche" width="900">

<img src="guide/car-photo.jpg" alt="La vista desde el asiento del conductor" width="640">

Para subir y bajar se usa el botón de siempre del juego.

## Escaleras

<img src="guide/es/ladder.svg" alt="Subir una escalera" width="900">

## Teléfono, comida y agua

- **Teléfono:** stick derecho apretado y stick izquierdo hacia arriba. Después te mueves con el stick derecho, **A** elige y **B** vuelve atrás.
- **Comer, beber y bucear:** agarre derecho, solo cuando el juego lo permite.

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
| Picture | Campo de visión, tamaño de imagen, 3D y pantalla plana |
| HUD | Panel del HUD: distancia, tamaño, altura y brillo |
| Controllers | Vibración, zona muerta y tipo de giro |
| Game | Imagen nítida, giro del cuerpo y pasos laterales |
| Body | Calibrar, altura, largo de brazos y jugar sentado |
| Weapons | Dos manos, punto de mira, retroceso, recarga, lanzar y coger |

## Archivos de ajustes

Están en la carpeta de mods, junto a los DLL, y el menú los escribe por ti: `vivr_host.toml` (imagen, HUD y mandos), `vivr.toml` (cámara, cuerpo y armas) y `vivr_hud.toml` (HUD).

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
| El juego se cierra al arrancar | A veces pasa también sin mods: ábrelo otra vez |

Si el juego se cierra, manda `vivr_host.log` y `vivr.log` en un [aviso de fallo](https://github.com/vilaherba-design/gta6-vr/issues/new/choose).

## Fallos conocidos

- Las escaleras altas, los revólveres y las granadas cegadoras están sin probar.
- Al mirar recto hacia abajo agachado, aún se puede cortar una esquina de la manga.
- Las novedades de la 0.9.175 (coger y lanzar cosas, escaleras, jugar sentado) solo se han probado con unas gafas simuladas.
