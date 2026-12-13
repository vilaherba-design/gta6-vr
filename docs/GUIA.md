# Guía de juego

*In English: [GUIDE.md](GUIDE.md).*

Cómo activar la VR, configurarla y jugar. Para instalar el mod, mira el [README](../README.md#install-players)
o `INSTALL.txt` dentro del zip de la release.

## Antes de empezar

- **Ajustes de larp (F10):** generación de fotogramas **apagada** y HDR **apagado**. Los
  fotogramas generados no llevan la posición de la cabeza y hacen temblar la imagen. No uses la
  vista en primera persona de larp (F7) en VR.
- **Gafas:** abre Virtual Desktop en el PC y conecta las Quest 3 **antes** de arrancar el juego.
  VDXR tiene que ser el runtime OpenXR activo (Virtual Desktop lo pone).
- **Teclado:** BloqNum **encendido** (las teclas del mod están en el teclado numérico).
- Ropa: de momento queda mejor una camiseta de manga corta (una manga larga puede estirarse un
  momento).

## Activar la VR

1. Arranca el juego con larp. En las gafas verás primero el juego en una pantalla grande plana.
2. Cuando ya estés jugando (no en un menú ni en una escena), pulsa **Numpad0** en el teclado, o
   abre el menú VR y elige **VR encendida**. Ahora la vista es tu cabeza.
3. Ponte de pie (o sentado) como vayas a jugar, mira al frente y pulsa **Numpad5** para
   recentrar.
4. La primera vez: menú VR > **Cuerpo** > **Calibrar**. Ponte recto con los brazos en cruz hasta
   que el aviso diga que está calibrado. Así el cuerpo y las manos se ajustan a tu altura y a tus
   brazos.

En escenas, llamadas, tiendas y otras cámaras del juego las gafas vuelven solas a la pantalla
plana, y después vuelven a la VR.

## Controles

### Mandos de las Quest (a pie)

| Mando | En el juego |
|-------|-------------|
| Palanca izquierda | Andar (hacia donde miras; de lado y hacia atrás sin girarse) |
| Palanca derecha | Girar (suave, o por saltos si lo pones en el menú) |
| Gatillo derecho | Disparar / acelerar (RT) |
| Gatillo izquierdo | Apuntar (LT) |
| A, X, Y | A, X, Y del mando |
| B | Tiempo bala (L3+R3 del juego); con `b_bullet_time = false` en `viper_vr_host.toml` es agacharse (B) |
| Pulsar la palanca izquierda | L3 |
| Pulsar y soltar la palanca derecha | R3 |
| Botón de menú (mano izquierda) | Start (menú de pausa) |
| Palanca derecha pulsada + palanca izquierda | Cruceta |
| Palanca derecha pulsada + botón de menú | View / Back (mapa) |
| **Las dos palancas pulsadas medio segundo** | **Menú VR** |
| Agarres | Sacar y guardar armas del cuerpo (fundas), coger el arma con las dos manos |

Tus manos son las del personaje: los brazos y los dedos siguen a los mandos, y el arma dispara
hacia donde apunta en tu mano.

### Armas

- **Sacar un arma:** lleva la mano a donde se lleva el arma y pulsa el agarre: pistolas en las
  caderas (la primera a la derecha, la segunda a la izquierda), armas largas en los hombros, el
  resto (cuerpo a cuerpo, arrojadizas) en el pecho. El mando vibra cuando la mano está en una funda.
- **Guardarla:** lleva el arma a su sitio (o a uno libre) y pulsa el agarre.
- **A dos manos:** acerca la mano izquierda al arma (bajo el cañón en un fusil, junto a la mano
  derecha en una pistola). Se agarra sola y suelta al apartarla.
- **Recargar con la mano:** con la izquierda, baja al cinturón a por un cargador y vuelve a
  llevarla bajo el arma.
- **Punto de impacto:** Ctrl+Numpad0 muestra u oculta un punto donde dará la bala (también en el
  menú, "Punto de impacto").

### En el coche

- La vista es la cabina del coche; asómate para mirar por la ventanilla.
- La palanca izquierda conduce (adelante = acelerar, atrás = frenar/marcha atrás), gatillo
  izquierdo = freno de mano.
- Agarre derecho apunta, gatillo derecho dispara.
- Subir y bajar como siempre (el botón del juego).

### Tu cuerpo en la habitación

- Agáchate y asómate de verdad: el personaje se agacha y se inclina contigo.
- Da pasos de verdad: el personaje anda contigo hasta quedar otra vez bajo tu cabeza.

### Teclado (BloqNum encendido)

| Tecla | Qué hace |
|-------|----------|
| Numpad0 | VR encendida / apagada |
| Numpad5 | Recentrar (hacia donde miras pasa a ser "al frente") |
| Ctrl+Alt+M | Menú VR |
| Ctrl+Numpad0 | Punto de impacto sí / no |
| Ctrl+Alt+Num1 | HUD para las gafas sí / no (mod del HUD) |
| Ctrl+Alt+Num2 / Num3 | HUD más pequeño / más grande |
| Ctrl+Alt+Num8 / Num5 | HUD arriba / abajo |
| Ctrl+Alt+Num4 | Punto de mira central sí / no |

Las demás teclas Ctrl/Mayús + teclado numérico son pruebas de desarrollo: mejor no tocarlas
jugando.

## El menú VR

Se abre con **las dos palancas pulsadas**, o con **Ctrl+Alt+M**. Muévete con la palanca
izquierda (arriba/abajo elige fila, izquierda/derecha cambia el valor), **A** elige, **B** vuelve
atrás. Con el teclado: flechas, Intro, Retroceso. Con el menú abierto no andas. Los cambios se
aplican al momento y se guardan.

| Página | Qué ajustas |
|--------|-------------|
| VR encendida | VR sí / no |
| Imagen | Campo de visión, tamaño de imagen, retardo, predicción, relieve 3D y su fuerza, distancia y ancho de la pantalla plana, tamaño del menú |
| HUD | El panel del HUD: distancia, tamaño, altura, seguir la mirada, brillo |
| Mandos | Vibración, zona muerta de las palancas, giro (suave o por saltos y su ángulo) |
| Juego | Imagen nítida (sin desenfoque, grano ni viñeta), ocultar el cuerpo, girar el cuerpo, paso lateral, punto de impacto |
| Cuerpo | **Calibrar** (altura y brazos), altura, largo del brazo, la cámara manda, agacharse y asomarse, el cuerpo te sigue, ocultar la cabeza, armas a dos manos |

## Archivos de ajustes

Todo está en `<larp>\bin\mods\`, junto a los DLL. El menú los escribe por ti; edítalos a mano
solo para lo que no está en el menú (cada línea está explicada en el archivo):

- `viper_vr_host.toml`: imagen en las gafas, relieve 3D, panel del HUD, mandos. Los cambios
  guardados se aplican al momento, incluso con el juego abierto.
- `viper_vr.toml`: el mod (cámara, cuerpo, brazos, armas, teclas).
- `viper_vr_hud.toml`: el mod del HUD.

## Si algo falla

| Problema | Prueba esto |
|----------|-------------|
| No se ve nada en las gafas | Conecta Virtual Desktop antes de arrancar el juego; comprueba que `viper_vr_host.dll` está en `bin\mods`. |
| La imagen tiembla o se duplica | Generación de fotogramas apagada en larp (F10). |
| El mundo parece grande o con zoom | Menú > Imagen: enciende el relieve 3D (necesita DLSS como escalador), o ajusta campo de visión y tamaño de imagen. |
| Las manos o el cuerpo no te encajan | Menú > Cuerpo > Calibrar. |
| La vista mira hacia otro lado | Numpad5 (recentrar). |
| Mareo | Menú > Mandos: giro por saltos. Mantén los fps del juego lo más altos que puedas. |
| El juego se cerró | Manda `viper_vr_host.log` y `viper_vr.log` en un [informe de fallo](https://github.com/vilaherba-design/gta6-vr/issues/new/choose). |
