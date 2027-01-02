# Protocolo de pose VR (VRP1, VRG1 y VRH1)

Bloques de memoria compartida entre `vivr_host.dll` (la parte de las gafas, que Darner
carga desde `%LOCALAPPDATA%\darner\mods`) y el mod `vivr` (la parte del juego). Los tres los
**crea el host** cuando Darner hace su ventana de imagen. Como el juego corre dentro del proceso
de Darner, el mod los abre con `OpenFileMappingW` + `MapViewOfFile` (resueltos con
`viper::host::resolve_proc`).

Los tres usan un seqlock. Escritura: `seq += 1` (impar) → campos → `seq += 1` (par). Lectura: leer
`seq`, si es impar reintentar; leer campos; releer `seq` y descartar si cambió.

## VRP1: la pose de la cabeza (`Local\ViperVrPose`, 128 bytes)

Lo **escribe** el host en cada fotograma de las gafas (72 a 120 por segundo) y lo **lee** el mod
en cada llamada del hook.

| Offset | Tipo     | Campo        | Notas |
|-------:|----------|--------------|-------|
| 0      | u32      | magic        | `0x31505256` ("VRP1") |
| 4      | u32      | version      | 1 |
| 8      | u32      | seq          | seqlock; par y distinto de 0 cuando hay pose. Identifica la pose |
| 12     | u32      | flags        | bit0 orientación válida, bit1 posición válida, bit2 AER activo (sin uso), bit3 FOV válido |
| 16     | u64      | time_us      | microsegundos desde que empezó la sesión de las gafas |
| 24     | f32 x4   | orient       | cuaternión OpenXR (x, y, z, w): +X derecha, +Y arriba, -Z delante |
| 40     | f32 x3   | pos          | metros, espacio LOCAL de OpenXR |
| 52     | f32      | ipd          | metros |
| 56     | f32 x4   | fov_left     | campo de visión con que debe dibujar el juego: angleLeft, angleRight, angleUp, angleDown (radianes). El mod usa `angleUp - angleDown` como FOV vertical (entre 60 y 120 grados). Desde vivr 0.9.190 también usa los horizontales: la forma de la vista es (tan angleRight - tan angleLeft) / (tan angleUp - tan angleDown). El host 0.5.51 pide una más estrecha que 16:9 con `square_view`; con 16:9 (hosts anteriores, o cuando no procede) el mod deja la del juego. El host 0.5.52 la ensancha un momento, también por encima de 16:9, mientras la cabeza gira rápido (`square_turn_ms`); el mod la acepta hasta 2,6 desde vivr 0.9.191. Con `lens_view` (host 0.5.107, vivr 0.9.203) son los ángulos de verdad del ojo izquierdo, distintos a cada lado; el FOV vertical es entonces 2·atan((tan angleUp - tan angleDown) / 2), que con ángulos iguales da lo de siempre |
| 72     | f32 x4   | fov_right    | igual que fov_left; con `lens_view` (host 0.5.107), lo mismo en el espejo (el mod solo lee fov_left) |
| 88     | u32      | eye          | 0 (reservado para AER) |
| 92     | u32      | frame        | contador de fotogramas de las gafas |
| 96     | u32      | lock_period  | (host 0.5.38) periodo del límite de imágenes, en µs; 0: sin límite. Los campos 96 a 111 van fuera del contador `seq` |
| 100    | i32      | lock_held    | cuánto esperó la última presentación, en µs; negativo: llegó tarde |
| 104    | u32      | lock_count   | presentaciones con el límite puesto |
| 108    | u32      | pose_age     | antigüedad de la pose de la última imagen al enviarla a las gafas, en µs; 0: sin dato |
| 112    | 16 bytes | reservado    | a cero |

Si `seq` no cambia en 500 ms, o falta el bit0, el mod considera que no hay gafas.

Conversión a ejes del juego (x derecha, y delante, z arriba): `game = (x, -z, y)`.

## VRG1: lo que hizo el mod (`Local\ViperVrGame`, 64 bytes)

Lo **escribe** el mod (v0.3 o posterior) cada vez que gira la cámara y lo **lee** el host en cada
`Present` de Darner. Con esto el host enseña cada imagen del juego con la pose de cabeza con que
se dibujó, y pasa a pantalla plana cuando el mod no está girando la cámara con la cabeza.

| Offset | Tipo     | Campo        | Notas |
|-------:|----------|--------------|-------|
| 0      | u32      | magic        | `0x31475256` ("VRG1"), lo pone el host |
| 4      | u32      | version      | 1 |
| 8      | u32      | seq          | seqlock |
| 12     | u32      | flags        | bit0: la cámara del mod está en pantalla y esta llamada la giró con una pose de las gafas; bit 1 (valor 2) GAME_STRAFE: a pie, con un arma en la mano y el stick de lado o hacia atrás; el host mantiene el gatillo izquierdo (apuntar) mientras esté puesto y las llamadas del mod sigan llegando (caduca a los 300 ms). bit 2 (valor 4) GAME_SNAP (mod 0.9.26, host 0.4.3): giro por pasos; mientras esté puesto (y las llamadas sigan llegando, 300 ms) el host no da al juego el empuje lateral de la palanca derecha de los mandos y le da `turn_rx` en su lugar. Bits 3 y 4 (valores 8 y 16) GAME_HOLSTER_L / GAME_HOLSTER_R (mod 0.9.61, host 0.5.1): la mano izquierda / derecha está en una funda del cuerpo (holster.rs); el host no da al juego ese agarre como LB/RB (retrasa 80 ms cada pulsación del agarre de los mandos para saberlo) y hace vibrar el mando al entrar. Bit 5 (valor 32) GAME_ON_FOOT (mod 0.9.87, host 0.5.4): VR encendido, el jugador va a pie (no en vehículo) y el menú VR está cerrado; con `move_dir = hand` en el host (y las llamadas del mod llegando, 300 ms) el host gira la palanca izquierda de los mandos Quest (no la de un mando de Xbox) por d = yaw de la mano izquierda - yaw de la cabeza (sobre +Y, positivo a la izquierda), para que empujar hacia delante lleve hacia donde apunta la mano izquierda. El mod lo quita en cualquier otro caso y al apagar VR. El menú VR no usa un bit: usa el contador del offset 60. Bit 7 GAME_ROOM_STEP: el empuje de los offsets 44 y 48. Bit 8: en un vehículo. Bit 9 GAME_FISTS: a pie con las manos vacías; junto con el bit 26 GAME_NO_FIRE (mod 0.9.204, host 0.5.111) no son puños sino un cuchillo o un bate en la mano derecha: solo ella golpea, con su gatillo apretado y un movimiento rápido (X para el juego), y el juego no recibe el gatillo derecho (un host anterior los toma por puños y golpea igual). Bit 10 GAME_PHONE (mod 0.9.164, host 0.5.32): móvil fuera; la palanca derecha es la cruceta y B es B. Bit 11 GAME_RB (0.9.166, 0.5.33): nadando o con comida en la mano; el agarre derecho llega como RB aunque `right_grip = false`. Bit 12 GAME_USING (0.9.167, 0.5.34): a pie usando algo (un cajero); los botones son los del juego. Desde el mod 0.9.272 también con las manos vacías y el gatillo derecho pulsado varias veces, o mantenido sin nadie cerca, con la mano quieta (minijuegos como el de la pistola ganzúa, minigame.rs), y desde el 0.9.274 mientras el juego tiene la palanca derecha o los dos gatillos para un minijuego (inputs.rs). Bit 13 GAME_NO_B (0.9.168, 0.5.36): el móvil está saliendo o guardándose; el juego no recibe B. Sin GAME_PHONE (mod 0.9.269, host 0.5.177) es otra cosa: con GAME_USING, el sedal de la caña está en el agua (los botones son los del juego, también B, pero el agarre derecho, que sujeta la caña, no llega como RB); solo, el jugador mira por los prismáticos y la palanca derecha es su aumento, no el móvil ni el radar.; bits 16 a 23 (mod 0.9.174, host 0.5.37): el último disparo, bits 16-18 cuenta, 19-22 tipo de arma, 23 la mano izquierda la sujeta. Bit 29 (valor 536870912) GAME_WHEEL (mod 0.9.188, host 0.5.49): la rueda de armas está abierta sobre la vista 3D (la cámara del mod está apagada y el mod pone su vista en cada fotograma); el host deja ver el centro del panel aunque `ui_hide_reticle` esté puesto. Bit 30 (valor 1073741824) GAME_AT_WHEEL (mod 0.9.192, host 0.5.63): el jugador conduce un coche y el mando izquierdo está donde el volante; si su agarre se cierra ahí coge el volante (el host no da ese agarre al mod: `grip` 0 en VRH1), y si no, la pistola. Dos parejas que no se dan de otro modo (mod 0.9.230, host 0.5.130): GAME_FISTS con GAME_AT_WHEEL (a pie, `real_punches`) dice que el propio mod pega con los puños, y el host no pulsa X ni vibra por un gesto rápido, pero sigue sin dar los gatillos al juego; GAME_FISTS con GAME_IN_VEHICLE (`wheel_horn`) es una mano que empuja el centro del volante, y el host pulsa la palanca izquierda (el claxon) mientras dure. Otra (mod 0.9.247, host 0.5.152): GAME_ON_FOOT con GAME_IN_VEHICLE es una mano que suelta lo que lanza, y el host aprieta el gatillo derecho del juego mientras dure. Otra (mod 0.9.271, host 0.5.179): GAME_ON_FOOT con el bit 14 GAME_FLYING (en un avión o helicóptero, que nunca va con el jugador a pie) es que cerca hay algo que el juego deja recoger del suelo, y el host hace de un toque del agarre izquierdo un toque de LB. Para la vibración de un golpe, del claxon o de un choque con alguien (`people_stagger`, mod 0.9.231) el mod pone GAME_HOLSTER_L / GAME_HOLSTER_R durante 60 ms. Bit 31 (valor 2147483648) GAME_SCENE (mod 0.9.200, host 0.5.104): una escena del juego se ve alrededor de la cabeza (`scenes_3d`); la cámara es la de la escena y la mirada, la de las gafas. Solo van con él los bits 0 y 25; el host no tapa el centro del panel y no junta en los dos ojos planos distintos |
| 16     | u32      | applied_seq  | el `seq` de VRP1 de la pose aplicada (0: ninguna) |
| 20     | u32      | calls        | cuenta las llamadas que giraron la cámara |
| 24     | f32      | fov_deg      | FOV vertical puesto a la cámara, en grados |
| 28     | i32      | turn_rx      | con GAME_SNAP: empuje lateral de la palanca derecha que debe ver el juego (-32767 izquierda a 32767 derecha) |
| 44     | i32      | paso x       | con el bit 7: empuje lateral de la palanca izquierda (-32767 a 32767) |
| 48     | i32      | paso y       | con el bit 7: empuje hacia delante |
| 56     | u32      | en pausa     | 1 con el menú o el mapa del juego abierto (mod 0.9.161, host 0.5.31) |
| 60     | u32      | menú VR      | contador que cambia mientras el menú VR está abierto |

Lo que no sale en la tabla está reservado.

Si `calls` no cambia en 500 ms, el host considera que el mod no está girando la cámara.

El host guarda lo leído en cada `Present` y a la imagen que se presenta le asigna lo que leyó
`delay_frames` presentaciones antes (ajuste del host): es lo que tarda el juego en enseñar lo que
el mod giró.

## VRH1: las manos (`Local\ViperVrHands`, 128 bytes)

Lo **escribe** el host (0.3 o posterior) en cada fotograma de las gafas, con la posicion de agarre
("grip pose" de OpenXR) de cada mando Touch, y lo **lee** el mod (0.7.1 o posterior) en cada
llamada del hook para llevar las manos del personaje a los mandos.

| Offset | Tipo     | Campo        | Notas |
|-------:|----------|--------------|-------|
| 0      | u32      | magic        | `0x31485256` ("VRH1") |
| 4      | u32      | version      | 1 |
| 8      | u32      | seq          | seqlock |
| 12     | u32      | flags        | mano izquierda en los bits 0-7, derecha en los bits 8-15: bit0 orientacion valida, bit1 posicion valida, bit2 el mando se esta viendo ahora (si no, las gafas lo estiman). Bit 16 (host 0.4.3): la palanca derecha esta en 112. Bit 20 (valor 1048576, host 0.5.77, mod 0.9.193): la mano izquierda tiene cogido el volante (su `grip` llega a 0); el mod guarda la pistola que llevara en ella |
| 16     | u64      | time_us      | microsegundos desde que empezo la sesion de las gafas |
| 24     | u32      | head_seq     | el `seq` de VRP1 publicado en el mismo fotograma |
| 28     | u32      | frame        | contador de fotogramas de las gafas |
| 32     | 40 bytes | izquierda    | ver abajo |
| 72     | 40 bytes | derecha      | ver abajo |
| 112    | f32 x2   | palanca derecha | x (derecha +), y (delante +), de -1 a 1, sin zona muerta; valida con el bit 16 de flags (host 0.4.3). La lee el mod para el giro por pasos |
| 120    | 8 bytes  | reservado    | a cero |

Cada mano (40 bytes): `orient` f32 x4 (cuaternion OpenXR x, y, z, w), `pos` f32 x3 (metros, el
mismo espacio LOCAL que la cabeza de VRP1 y para el mismo instante; con `hands_ahead`, host 0.5.123, hasta 70 ms despues), `trigger` f32 (gatillo, 0 a
1), `grip` f32 (agarre, 0 a 1), 4 bytes reservados.

Si `seq` no cambia en 500 ms, o a una mano le faltan los bits 0 y 1, el mod deja ese brazo a la
animacion del juego. El mod usa la mano respecto a la cabeza (`pos` de la mano menos `pos` de
VRP1), girada igual que gira la camara, y la pone a esa distancia de la camara del juego.

## VRC1: la cámara de cada fotograma (`Local\VivrCam1`, 784 bytes, versión 3)

La **crea** el host (0.5.19 o posterior; desde 0.5.51 siempre, antes solo con `puredark`) y la **escribe** el
mod (0.9.143 o posterior) en cada fotograma que arma el juego. Cabecera de 16 bytes: 0 magic `0x31435256`
("VRC1"), 4 versión, 8 la cuenta más nueva. Luego 8 huecos de 96 bytes en 16 + (cuenta % 8) * 96:

| Offset | Tipo     | Campo   | Notas |
|-------:|----------|---------|-------|
| 0      | u32      | cuenta  | la misma que en VRG1; se escribe la última (0 mientras se rellena) |
| 4      | u32      | eye     | 0 ninguno, 1 izquierdo, 2 derecho |
| 8      | f32      | fov_deg | FOV vertical en grados |
| 12     | f32 x2   | near, far | metros |
| 20     | u32      | seq     | el `seq` de VRP1 de la pose con que se dibujó |
| 24     | f32 x16  | matriz  | filas derecha, delante, arriba, lugar (mundo, Z arriba) |
| 88     | f32      | aspect  | (versión 2, vivr 0.9.190, host 0.5.51) forma de la vista (ancho entre alto, en tangentes) si no es la de la imagen; 0: la de la imagen. La imagen llega entonces comprimida a lo ancho y el host la enseña con sus ángulos |
| 92     | i16 x2   | shift   | (versión 3, vivr 0.9.203, host 0.5.107) cuánto se apartó la vista del centro, en partes de 1/32767 de media imagen: la mitad baja, hacia arriba; la alta, hacia la derecha. El bit 0 va siempre a 1 y dice que el mod sabe hacerlo (no cuenta en el número). Los bordes están en las tangentes tx·(x ± 1) y ty·(y ± 1). 0: un mod de antes |

La versión 2 solo da uso a un campo reservado: un mod o un host de antes dejan el 88 a cero y la imagen
sigue siendo 16:9. La versión 3 hace lo mismo con el 92: el host solo pide la vista de cada ojo cuando ha visto
ese bit, y un host de antes no la pide nunca.

## VRV1: qué enseñan las gafas (`Local\VivrView1`, 24 bytes)

Lo **crea y escribe** el host (0.5.31 o posterior) en cada fotograma de las gafas y lo **lee** `vivr_hud`
(0.2.3 o posterior), que solo encoge el HUD con la imagen alrededor de la cabeza.

| Offset | Tipo | Campo   | Notas |
|-------:|------|---------|-------|
| 0      | u32  | magic   | `0x31565256` ("VRV1") |
| 4      | u32  | version | 1 |
| 8      | u32  | around  | 1 imagen alrededor de la cabeza, 0 pantalla plana |
| 12     | u32  | reservado | a cero |
| 16     | u64  | tick    | `GetTickCount64` del último fotograma de las gafas |

## VRL1: el láser en los menús del juego (`Local\VivrLaser1`, 64 bytes)

Lo **crea** el host (0.5.151 o posterior). Con `menu_laser = true` el host escribe en cada fotograma de las
gafas dónde toca la pantalla plana el rayo del mando derecho; el mod (0.9.247 o posterior) busca qué hay ahí
en el menú del juego, lo elige y contesta. El host convierte el gatillo derecho en A solo si el mod dice que
hay algo que elegir, así que con un mod de antes el gatillo sigue siendo el gatillo.

| Offset | Tipo | Campo   | Quién | Notas |
|-------:|------|---------|-------|-------|
| 0      | u32  | magic   | host  | `0x314C5256` ("VRL1") |
| 4      | u32  | version | host  | 1 |
| 8      | u32  | seq     | host  | impar mientras se escriben los cuatro siguientes |
| 12     | u32  | on      | host  | bit 0: el rayo da en la pantalla; bit 1 (valor 2): la opción está puesta (el mod se prepara antes del primer menú) |
| 16     | f32 x2 | x, y  | host  | dónde, de 0 a 1 desde la esquina de arriba a la izquierda de la imagen |
| 24     | u32  | presses | host  | sube uno con cada gatillo apretado sobre algo |
| 28     | u32  | reservado |     | a cero |
| 32     | u32  | beat    | mod   | sube uno con cada respuesta; si no cambia en 250 ms, la respuesta no vale |
| 36     | u32  | found   | mod   | 0 no hay ninguna página del juego abierta, 1 hay una, 2 hay algo que elegir donde da el rayo |
| 40     | u32  | heard   | mod   | el último `presses` para el que ha elegido algo; solo entonces llega A al juego (si tarda más de 400 ms, no llega) |
| 44     | u32 x5 | reservado |   | a cero |

## VRK1: marcas en el espacio (`Local\VivrMarks1`, 192 bytes, versión 4)

Lo **crea** el host (0.5.42 o posterior) y lo **escribe** el mod con cada fotograma: dónde van, sobre la imagen
dibujada con esa misma pose, los anillos de ayuda, la mira telescópica, el punto de impacto, las balas del arma
y los subtítulos de quien habla.

| Offset | Tipo | Campo   | Quién | Notas |
|-------:|------|---------|-------|-------|
| 0      | u32  | magic   | host  | `0x314B5256` ("VRK1") |
| 4      | u32  | version | host  | 2: `kind` 2; 3: `kind` 3; 4 (host 0.5.167): 192 bytes, seis marcas, `kind` 4 y 5 |
| 8      | u32  | seq     | mod   | impar mientras se escribe |
| 12     | u32  | pose    | mod   | el `seq` de VRP1 con el que se dibujó la imagen; 0: ya no hay marcas |
| 16     | u32  | count   | mod   | cuántas: hasta 6 (hasta 4 con un host de versión 3 o menos) |
| 20     | u32 x3 | reservado |   | a cero |
| 32     | 20 bytes cada una | | mod | f32 x, y, z (espacio de las gafas, OpenXR LOCAL, metros), f32 radio (0,005 a 0,5 m), u32 `kind` |

`kind`, en su byte bajo: 0 anillo «ve ahí», 1 anillo «ya estás», 2 mira telescópica (encima, el aumento por 100),
3 punto de impacto, 4 balas del arma (bits 8 a 19, cuántas; bit 20, quedan pocas; bits 21 a 31, las guardadas
más una, 0 si no se sabe, mod 0.9.268), 5 la cabeza de quien dice la línea que hay en pantalla (bit 20, es una
línea larga). Un mod de antes sigue valiendo con este host, y un host de antes con este mod: el mod mira la
versión y no escribe lo que el host no conoce.

## VRW1: el reloj de la muñeca (`Local\VivrWatch1`, 64 bytes)

Lo **crea** el host (0.5.167 o posterior) y lo **escribe** el mod (0.9.258 o posterior) diez veces por segundo.

| Offset | Tipo | Campo   | Quién | Notas |
|-------:|------|---------|-------|-------|
| 0      | u32  | magic   | host  | `0x31575256` ("VRW1") |
| 4      | u32  | version | host  | 1 |
| 8      | u32  | seq     | mod   | impar mientras se escribe |
| 12     | u32  | beat    | mod   | sube uno cada vez; si no cambia en 1,5 s, lo dicho no vale |
| 16     | u32  | flags   | mod   | 1: lo demás vale; 2: el jugador vive; 4: lleva chaleco; 8: tiene en la mano un arma con balas |
| 20     | u32  | clock   | mod   | la hora del juego por 256, más el minuto |
| 24     | f32  | health  | mod   | vida, de 0 a 1 |
| 28     | f32  | armour  | mod   | chaleco, de 0 a 1 |
| 32     | u32  | stars   | mod   | estrellas, más las que puede haber ahora como mucho por 256 |
| 36     | u32  | clip    | mod   | balas en el arma |
| 40     | u32 x6 | reservado |   | a cero |
