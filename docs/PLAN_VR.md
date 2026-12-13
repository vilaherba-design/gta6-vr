# Plan del mod de VR para GTA VI (Meta Quest 3)

Actualizado el 4 de diciembre de 2026, con lo aprendido de dos proyectos:

- El port de VR de Cyberpunk 2077 (github.com/dariulone/cyberpunk-vr-port, licencia MIT).
- FRIK, el cuerpo completo de Fallout 4 VR (github.com/rollingrock/Fallout-4-VR-Body, licencia GPL-3.0).

Los estudios completos (en inglés, con las referencias exactas al código) no están en este repositorio todavía; pídelos en un issue si los necesitas.

## La meta

Algo parecido a VRIK de Skyrim: ves el juego con las gafas, la cámara sigue tu cabeza, tienes cuerpo y brazos que siguen a tus manos, apuntas con la mano y guardas las armas en fundas.

## Lo más importante que hemos aprendido

1. **Los tirones no se arreglan con más FPS.** GTA VI en Darner va a unos 15-45 fps y eso no va a cambiar mucho. Hacen falta dos cosas:
   - mover la cámara del juego en cada fotograma, no con el temporizador de VIper, que va a saltos (5-6 veces por segundo y paradas de medio segundo);
   - saber con qué posición de la cabeza se dibujó cada imagen. Con ese dato, las gafas corrigen el giro de la cabeza a 72-90 Hz aunque el juego vaya a 30.
2. **Capturar la ventana del juego desde un programa aparte siempre daría tirones**, porque así no se puede saber con qué posición se dibujó cada imagen. Por eso cambia el plan de la imagen (ver abajo).
3. **3D de verdad no**: dibujar el juego dos veces, o alternar un ojo y otro, haría el juego el doble de lento o dejaría cada ojo a 12-15 imágenes por segundo. Primero imagen "mono" (la misma en los dos ojos, estable y cómoda). Después, un 3D aproximado hecho a partir de la profundidad de cada imagen (la técnica OSR del port de Cyberpunk).
4. **La cabeza**: FRIK no borra la cabeza. Coloca el cuerpo un poco detrás de la cámara y echa la cabeza hacia atrás. Para eso hay que mover los huesos en cada fotograma, después de la animación. Mientras no lo tengamos, ocultamos el cuerpo entero, o más adelante solo sombrero, gafas y pelo.
5. **Suavizar**: nunca el giro de la cabeza (eso marea). Solo las subidas y bajadas del cuerpo (escaleras, bordillos, aterrizajes).
6. **Mandos de Quest**: se "mezclan" con el mando de Xbox que Darner le da al juego, sin tocar el juego.
7. **Brazos, apuntar, fundas y volante**: las matemáticas se pueden copiar de los dos proyectos. Los puntos donde engancharse al motor de GTA VI hay que buscarlos desde cero.

## Cambio de plan: cómo llega la imagen a las gafas

- **Antes**: un programa puente aparte que captura la ventana de Darner y la envía a las gafas.
- **Ahora**: un DLL, `vivr_host.dll`, que Darner carga él solo desde su carpeta de mods (`%LOCALAPPDATA%\darner\mods`). Comprobado en el código de Darner (`play.rs`, función `load_mods`): carga cada `.dll` de esa carpeta antes de arrancar el juego, tanto desde el lanzador como desde la línea de comandos.
- **Sigue siendo el Darner normal**, sin modificarlo, y cualquiera podrá usarlo.
- **Por qué**: dentro de Darner podemos coger cada imagen justo cuando se termina, saber con qué posición de la cabeza se dibujó y, más adelante, leer también la profundidad (para el 3D).
- **El programa aparte** queda solo para pruebas.
- **Riesgo**: si el DLL falla, se cierra el juego. Por eso cada enganche irá protegido y anotará en un log lo que hace.

El mod de VIper (`vivr.dll`) sigue haciendo la parte de dentro del juego (cámara, personaje, huesos). Los dos se comunican por una memoria compartida (`Local\ViperVrPose`, ver `PROTOCOLO_POSE.md`), que habrá que ampliar a una versión 2.

## Pasos

### Paso 1: base de VR

**1a. Cámara suave (en curso).**
- La versión 0.2 de `vivr` mueve la cámara en cada llamada del juego al mod (unas 30 por segundo), en lugar de 5-6 veces por segundo.
- Cada 30 segundos, y otra vez al apagar la VR, escribe una línea `vr diag` en `mods\vivr.log` con lo que mide (llamadas por segundo, saltos, hilos, coste). Con eso sabremos si basta.
- Si no basta: buscar un punto del juego que pase exactamente una vez por fotograma (candidatos en el anexo A).

**1b. Que no se vea el interior de la cabeza.**
- Ahora, en la 0.2: se oculta todo el cuerpo mientras la VR está activa (`hide_body = true` en `hotreload\vivr.toml`). Se puede desactivar. Vuelve a verse en las cinemáticas y cuando la cámara de otro script ocupa la pantalla (una tienda, una escena de misión).
- Siguiente:
  - quitar solo sombrero, gafas y pelo (VIper trata el pelo como una prenda más);
  - probar un `near_clip` mayor (el mod de ejemplo de primera persona usa 0.28);
  - adelantar la cámara según la velocidad al correr.
- Medir antes de decidir: ¿la cámara entra en la cabeza porque la animación de correr inclina la cabeza, o porque la cámara va un fotograma tarde?
- Más adelante, al estilo FRIK: echar la cabeza hacia atrás y poner el torso detrás de la cámara (necesita el paso 3).

**1c. Imagen en las gafas.**
- `vivr_host.dll` con OpenXR, sobre el mismo dispositivo gráfico de Darner.
- Imagen mono con la posición exacta de la cabeza con la que se dibujó.
- Un hilo propio a la frecuencia de las gafas, que reenvía la última imagen si el juego aún no ha terminado otra.
- Primero con un simulador de OpenXR, después con las Quest 3 por Link o Air Link.

**1d. 3D aproximado** a partir de la profundidad (OSR del port de Cyberpunk).

**Ajustes de Darner para jugar en VR:**
- Generación de fotogramas (FG) apagada: las imágenes inventadas no tienen posición de cabeza.
- HDR apagado.
- Juego fijado a 30 fps con las gafas a 90 Hz, o a 24 fps con las gafas a 72 Hz (`DARNER_FRAME_INTERVAL_MS` = 33.333 o 41.667).

### Paso 2: mandos de Quest

- El DLL de Darner lee los mandos con OpenXR y los mezcla con el mando de Xbox: botones sumados; de gatillos y sticks, el valor más fuerte.
- Giro suave con el stick derecho, como ahora. Giro por saltos como opción.
- La vibración del juego pasa a los mandos.
- No hay que tocar el juego para esto.

### Paso 3: cuerpo y brazos (IK)

- Hay que encontrar el punto del juego donde los huesos del jugador ya están animados y aún no se han dibujado. Es el trabajo de investigación más grande.
- VIper ya conoce el esqueleto (offsets en el anexo C), pero nadie lo ha probado en el juego.
- Primer paso: volcar los huesos del personaje (nombres, padres y posición de reposo) para confirmar el formato.
- Después:
  - brazos con IK de dos huesos y clavícula (matemáticas del port de Cyberpunk y de FRIK);
  - cuerpo detrás de la cámara;
  - las piernas siguen con la animación de GTA.

### Paso 4: apuntar con la mano, fundas, gestos

- **Primero sin investigación**: un rayo desde el mando que gira la cámara de apuntar del juego hacia donde señalas, para que el juego dispare con sus propias reglas.
- **Después**: cambiar el origen del disparo al cañón del arma en la mano (investigación difícil).
- **Fundas**: zonas alrededor del cuerpo. Al cerrar la mano en una zona se saca o guarda el arma, y vibra.
- **Gestos con los dedos**: cuando tengamos los huesos de los dedos.

### Paso 5: extras

- Volante: el ángulo entre las dos manos se convierte en el stick izquierdo.
- Calibración: de pie o sentado, altura de los ojos, largo de los brazos y escala.
- Viñeta de confort y giro por saltos en coche, porque a 30 fps marea.

## Lo que todavía hay que medir o comprobar

- Si el mod recibe una llamada por fotograma (lo dirá `vr diag` de la 0.2).
- Los fps reales en tu PC con tus ajustes de Darner.
- Qué pasa con la sombra, las manos y el arma al ocultar el cuerpo.
- Qué prendas lleva el personaje (para quitar solo sombrero, gafas y pelo).
- El formato real del esqueleto en GTA VI 1.0.2.1.
- Cómo crea Darner su cadena de imágenes (formato, cola, Streamline). El código de esa parte (`darner-gpu`) no está en nuestra copia, así que lo diremos con un DLL que solo anote en el log.
- Si las Quest 3 por Link o Air Link aceptan el dispositivo gráfico de Darner.

## Licencias

- **Port de Cyberpunk (MIT)**: se puede copiar y adaptar, conservando su aviso de copyright ("Copyright (c) 2026 dariulone") en cada archivo copiado o en un archivo NOTICE.
- **FRIK (GPL-3.0)**: se puede copiar si nuestro mod es GPL-3.0. VIper ya pide GPL-3.0 para su tienda. Hay que conservar sus avisos y dar crédito a rollingrock, ArthurHub, Shizof y prog.
- **No copiar código de**:
  - OFXR-Bridge, HIGGS ni PLANCK: son GPL y el port solo tomó ideas de ellos;
  - AFW: es cerrado.
- **Darner**: copia partes GPL (de VIctory). Un DLL aparte que Darner carga y que no copia su código puede tener su propia licencia.
- **El juego**: nada de Rockstar en el repositorio. Las direcciones de memoria y los puntos de enganche se publican como datos, nunca como volcados.

## Anexo técnico (para programar)

Direcciones (RVA) de GTA VI 1.0.2.1 sacadas del código de VIper y Darner. **Ninguna está probada en el juego.**

### A. Candidatos para un enganche una vez por fotograma (de más barato a más caro)

1. La llamada de VIper a los mods (`Cheat_ProcessPadInput`, 0x01BAE8B0). Medir si pasa una vez por fotograma; la 0.2 ya la usa en cada llamada.
2. Otra llamada en la función de lectura del mando, junto a la que usa kbm (0x007A42EC). Quedan pocas libres: kbm ocupa 31 llamadas y un salto.
3. El paso de simulación de Darner: +0x22264D0 (pasa el tiempo del fotograma) y +0x2226040 (calcula el paso). Es el principio del fotograma.
4. Detour después de `camOrbitAimRigNode::Update` (0x0420A0E0) o de `camFirstPersonOrFreeCam::Update` (0x03220C70). Falta medir si corren en cada fotograma.
5. La cámara final: desensamblar el handler de `GET_FINAL_RENDERED_CAM_COORD` (0x03CD2F10) para encontrar dónde se guarda. Instantáneas de render: índice 0x0A210D14, instantáneas 0x09188CD0, tamaño 0x11E50.
6. El indicador "dentro de la actualización de scripts" (0x0AB7F998, sacado de `CAM_SCRIPT_CREATE`).

Para validar un candidato:
- poner una rotación conocida y ver que aparece en `GET_FINAL_RENDERED_CAM_ROT` (ojo: esa lectura es la del fotograma anterior);
- anotar llamadas por segundo e hilo.

### B. Enganches que ya están ocupados (no tocar)

- **VIper**: `Cheat_ProcessPadInput` 0x01BAE8B0.
- **kbm**: 0x007A42EC y sus 31 llamadas en la función del mando. kbm_prompts: `TEXT_GET_STRING` 0x10FBF80 y los iconos del HUD.
- **Darner**:
  - `look_pull` 0x00E4E3D0 (se libera con `DARNER_NATIVE_MOUSE=0`);
  - auto-centrado 0x007C5EE1;
  - ganchos en 0x02322EA0, 0x02323DF0, 0x02322A20, 0x02322DC0 y 0x022BF310;
  - redirecciones en 0x02322EC3 y 0x02323392;
  - con `DARNER_FRAME_INTERVAL_MS`: 0x1E0FC62, 0x224359A y 0x2241FDB.
- **Comportamiento de `viper::hooks`**:
  - devuelve `Ok(AlreadyPatched)` u `Ok(None)` en un sitio ya ocupado, sin error: hay que tratarlo como "no instalado";
  - no tiene forma de quitar un enganche: se queda hasta reiniciar el juego.

### C. Esqueleto (viper-layout `game.rs`, unas líneas 1226-1390)

- `CPed::GetSkeleton` 0x04E258A0.
- `crSkeleton::ConvertBoneIdToIndex` 0x000746E0.
- Transformaciones de 0x30 bytes. Falta saber si son matriz 3x4 o cuaternión + posición + escala, y si son locales o de objeto.
- Datos de hueso: en +0x28, de 0x50 bytes cada uno, con el id en +0x1C. Padres en +0x40, número de huesos en +0x6C.
- Ids de huesos: VIper los calcula con JOAAT de los nombres de GTA V (`SKEL_Head`, `SKEL_Neck_1`…). Son una suposición hasta que `ConvertBoneIdToIndex` devuelva índices válidos.
- `RD_HIDDEN_MASK` (+0x38C) y `COMP_FLAGS` (+0x4B, componentes de 0x60 bytes): podrían ocultar solo cabeza y pelo. Es un experimento: no sabemos qué hace cada bit.
- Ejes del mundo de GTA: x este, y norte, z arriba; el rumbo gira en sentido antihorario. "x derecha, y delante" solo vale en los ejes del personaje o de la cámara.

### D. Suavizado vertical de FRIK (para cuando la cámara la coloquemos nosotros)

Por eje, en cada fotograma:

- `e = actual - anterior`
- `a = limitar(|e|, 0.0014 m, 0.714 m)`
- `k = dt * a / (S/70 * D * m)`, con `dt` como máximo 0.05 s
  - S = 5, D = 1;
  - m = 0.5 en vertical cuando el personaje está quieto, si no 1;
  - limitar `k` a 1 es añadido nuestro.
- `nuevo = anterior + k * e`

Cuándo aplicarlo y cuándo reiniciar:
- Solo en vertical. FRIK lo trae también en horizontal, pero en GTA la vista se saldría del cuerpo al correr.
- No suavizar en el aire, haciendo ragdoll, escalando ni en vehículos.
- Reiniciar (`anterior = actual`) en saltos de más de 28.6 m, al subir o bajar de un vehículo, en escenas, al morir y en cargas.

Para manos y codos, FRIK usa una fracción que no depende de los fps: `1 - r^(min(dt, 3/90) * 90)`.

### E. Cámara en el cuello (port de Cyberpunk)

- La cámara va en la posición del cuello del esqueleto en reposo (no en la cabeza animada), 10-12 cm por delante.
- La inclinación de la cabeza de verdad se suma como desplazamiento.
- Para GTA hay que ajustar las medidas.
- La rotación se calcula con cuaterniones y se escribe junto con el FOV (`SET_CAM_ROT` con orden 2 y `SET_CAM_FOV`). Hay que comprobar la ida y vuelta con `GET_CAM_ROT`.

### F. Memoria compartida versión 2 (propuesta)

- Añadir:
  - un identificador para cada muestra de la cabeza;
  - el momento en que se mostrará la imagen (en unidades de QPC);
  - la posición de la cabeza, además de la rotación;
  - los dos mandos: pose de agarre, pose de apuntar, botones, toques y gatillos.
- Canal de vuelta: el identificador de la muestra que el juego aplicó en cada fotograma.
- Idea para leer esa etiqueta desde el render: codificar el identificador en los últimos decimales del FOV y leerlo en la llamada del juego a FidelityFX (`fov_y`).
