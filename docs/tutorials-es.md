<!-- The tutorials inside AQUILA. How a line is read: crates/os-app/src/help/tour.rs. The three languages have the same steps and the same {names}. -->

## Empieza aquí

### first-beat | Tu primer beat | 5
- win:playlist > channels :: Una canción nueva pregunta cómo empezar. Elige {Drums}, y aparece una pista con una batería. ¿No hay tarjetas? Haz clic primero en {New track}.
- win:rack :: Aquí hay un bombo, una caja y un charles. Cada fila es un sonido y cada cuadradito, un momento. Dieciséis cuadraditos son un compás.
- key:rack-steps > notes :: Activa el primer cuadradito de Kick. Cuatro cuadraditos forman un tiempo.
- key:rack-step-1-5|key:rack-steps > notes 3 :: Ahora los cuadraditos 5, 9 y 13 de la misma fila: un bombo en cada tiempo.
- key:transport > plays :: Pulsa Reproducir, o la barra espaciadora. El beat se repite mientras lo cambias.
- key:rack-step-2-5|key:rack-steps > notes 4 :: Pon Snare en 5 y 13, y luego Hat en uno sí y otro no. Nada se puede romper: Ctrl+Z deshace cada paso.
- key:transport > stops :: La barra espaciadora lo detiene. Eso es un beat, y es tuyo.

### first-song | De un beat a una canción | 5
- win:playlist :: Esta es toda la canción, de izquierda a derecha. Cada línea es una pista, y cada bloque toca lo que tiene dentro.
- win:playlist > clips :: Haz clic en un bloque y pulsa Ctrl+B: hay otro justo después. Los bloques se arrastran y se alargan por el borde.
- hint:New track > channels :: Haz clic en {New track} y elige {Instrument}. Un bajo o un piano van bien con un beat.
- key:piano-notes|win:piano > notes 4 :: Sus notas se escriben aquí. Haz clic en unas cuantas de la cuadrícula y luego pulsa la barra espaciadora para oírlas con el beat.
- win:playlist > edits :: Arrastra el bloque nuevo más a la derecha, para que entre más tarde. Una canción vive de lo que entra y sale.
- menu:file :: Abre {File} y elige {Save}. Guarda a menudo.

### find | Encuentra cualquier cosa en AQUILA | 2
- hint:Search functions (Ctrl+Shift+F) :: Nunca tienes que recordar dónde está una cosa. Haz clic en la lupa, o pulsa Ctrl+Shift+F, y escribe lo que quieres hacer.
- - :: Las palabras funcionan en inglés y en tu idioma, en cualquier orden: reverberación, dividir, metrónomo. Intro lo hace en el acto.
- key:browser|win:browser :: Aquí, al lado, están tus sonidos, los instrumentos y los efectos. Busca en la parte de arriba y luego arrastra lo que te guste a la canción.
- menu:help :: Deja el puntero sobre un control y te dice qué hace. Toda la guía está en {Help}, y no necesita internet.

### export | Envía tu canción a alguien | 3
- menu:file :: Abre {File} y elige {Export audio...}.
- - :: {Easy} te da un MP3 para mensajes y un WAV de 24 bits para todo lo demás. Elige uno, o los dos.
- - :: AQUILA escribe toda la canción, más rápido de lo que suena.
- - :: Escúchala una vez en tu teléfono. Lo que falta ahí les faltará a casi todos los que la van a oír.

## Grabar

### sound-card | Conecta tus altavoces y tu micrófono | 4
- key:audio-device :: Elige aquí con qué escuchas: auriculares, altavoces o una interfaz de audio.
- key:audio-buffer :: Este es el retardo. Pequeño para tocar y cantar, más grande si oyes chasquidos.
- key:midi :: Un teclado con cable USB aparece en esta página. Actívalo y pulsa una tecla para probarlo.
- - :: Eso es todo. AQUILA lo recuerda para la próxima vez.

### record-voice | Graba tu voz | 5
- hint:New track > tracks :: Haz clic en {New track} y elige {Record}. En la lista que se abre, elige la entrada de tu micrófono.
- hint:Arm this track for recording, then press Play. Right-click to choose an audio input.|win:playlist :: La R roja dice que la pista está lista. Habla: su nivel debe moverse, y nunca llegar al final.
- hint:Recording lead-in (Ctrl+P) - right-click for count-in or pre-roll :: Con esto activado, AQUILA cuenta antes de grabar, para que entres a tiempo.
- key:transport > plays :: Ponte auriculares, para que el micrófono no oiga la canción. Pulsa Reproducir y canta.
- key:transport > stops :: La barra espaciadora lo detiene. Lo que cantaste queda en la pista como un bloque.
- win:playlist :: ¿No te convence? Vuelve al principio y canta otra vez. Se guardan todas las tomas, y las mejores partes las eliges después.

### best-takes | Elige lo mejor de varias tomas | 4
- key:track-menu|win:playlist :: Haz clic derecho en la cabecera de la pista, luego {Clips and takes} y {Create take lanes / comp}.
- key:comp|win:playlist :: Pulsa G para la herramienta de comping, y arrastra sobre la parte que más te guste de cada toma.
- win:playlist :: Las partes elegidas forman una sola voz. Escucha las uniones y muévelas adonde respiras.
- - :: Las otras tomas se quedan debajo. Puedes cambiar de idea dentro de un año.

### tune-voice | Afina una voz | 4
- key:vocal|win:playlist :: Una pista con una voz tiene un micrófono pequeño. Haz clic en él, y las notas que cantaste se abren bajo la pista.
- - :: Cada bloque es una de tus notas. Arrástralo hacia arriba o hacia abajo hasta la línea que le toca.
- - :: {Correct} las pone todas en la tonalidad de la canción. Un poco menos que todas suena más humano.
- - :: La grabación en sí no cambia nunca. Apaga la afinación y tu voz queda como estaba.

### keyboard | Toca un instrumento y grábalo | 4
- hint:New track > channels :: Haz clic en {New track}, elige {Instrument} y toma uno que te apetezca tocar.
- run:Computer MIDI keyboard :: Tócalo en un teclado MIDI. Si no tienes uno, activa esto y las letras del ordenador tocan notas.
- key:record :: Mientras este botón está rojo, se guardan las notas que tocas. Un instrumento nuevo lo enciende solo.
- key:transport > plays :: Pulsa Reproducir y toca encima. La barra espaciadora lo detiene.
- key:piano-notes|win:piano :: Aquí está lo que tocaste. Arrastra una nota equivocada a la línea correcta. {Apply}, bajo {Quantize}, pone a tiempo las que llegan tarde.

## Escribir

### melody | Dibuja una melodía | 5
- win:piano :: Las notas agudas están arriba, las graves abajo, y el tiempo va hacia la derecha.
- key:piano-notes > notes 3 :: Haz clic en la cuadrícula para poner una nota. Arrástrala para moverla y tira de su borde para alargarla.
- key:transport > plays :: Pulsa Reproducir y escribe mientras se repite. Es la forma más rápida de oír qué encaja.
- hint:Choose piano roll key & hint:Choose piano roll scale & hint:Shows which rows belong to the scale|key:chords :: ¿No sabes qué notas encajan entre sí? Elige aquí una tonalidad y una escala, y marca {Highlight it}: las filas que encajan se ven más claras.
- key:piano-expression :: Las barras de abajo son la fuerza con la que se toca cada nota. Si son desiguales, suenan más a mano.

### chords | Escribe acordes sin teoría | 4
- key:chords :: Esto abre una página con todos los acordes que encajan con tu tonalidad. Alt+P hace lo mismo.
- - :: Haz clic en una tarjeta para elegir un acorde y óyelo. Pon tres o cuatro seguidos.
- - :: Escucha el borrador junto con la canción mientras lo cambias. Todavía no hay nada escrito.
- - :: {Insert notes} mete los acordes en el editor de notas como notas normales, que puedes mover.

### chop | Corta una muestra | 4
- key:browser|win:browser :: Busca un bucle o un trozo de un disco y arrástralo a la canción.
- win:playlist :: Haz clic derecho en él, luego {Time / stretching} y {Slice at transients…}. AQUILA encuentra cada golpe.
- win:playlist :: Cada trozo es ahora un bloque propio. Muévelos, deja algunos fuera, tócalos en otro orden.
- - :: Para tocar los trozos con un teclado, elige {Audio processing} y {Send source to ML Chop}: cada trozo tiene su tecla.

### loop-tempo | Un bucle a la velocidad justa | 3
- win:playlist :: El primer bucle que sueltas en una canción nueva le da su velocidad y su tonalidad.
- key:stretch :: Con esto activado, tira del borde de un bucle y se alarga sin cambiar de tono.
- win:playlist :: {Detect tempo and key}, al hacer clic derecho en un bucle, dice qué ha encontrado. {Fit to the song} hace el resto.

### players | Deja que otros toquen contigo | 4
- key:track-menu|win:playlist :: Haz clic derecho en la cabecera de una pista, luego {ML Arranger} y {Add drummer}. El baterista sigue lo que hay en ella.
- - :: También hay un bajista y uno para teclas, otro para sintetizador y otro para guitarra. Siguen tus acordes.
- hint:Open Arranger generator :: Esta es su sala: elige un estilo, mueve las secciones y dibuja cuánta energía tiene cada una.
- - :: Lo que tocan son notas normales. Cámbialas o dales otro sonido.

### stuck | Cuando no sabes cómo seguir | 3
- run:What now? :: Mira tu canción y pone tres ideas sobre la mesa. Primero lo que falta. En una canción vacía son formas de empezar.
- - :: Haz clic en una idea para oírla y luego compara {With it} y {Without it}. Las dos tienen el mismo volumen: solo deciden tus oídos.
- - :: {Keep it} la pone en tu canción, y de lo que hay ahora nacen tres ideas nuevas. Un solo Deshacer la quita.
- - :: ¿Camino equivocado? {Hear how it was…} está en el mismo menú de la Lista de pistas: ahí oyes la canción como era y recuperas lo que era mejor.

### study | Aprende de una canción que te gusta | 4
- run:How is it made?… :: Elige una canción de tu disco. AQUILA la escucha y muestra sus partes, las que se parecen del mismo color.
- - :: Haz clic en una parte para oírla. La línea muestra lo lleno que está cada compás: escucha qué pasa justo antes del estribillo.
- - :: Debajo ves cuándo entran los graves, el ritmo, los medios y los agudos. Pocas canciones empiezan con todo a la vez.
- - :: {Lay its plan in the Playlist} escribe sus partes sobre tus compases, con bloques vacíos para llenar. Lo que vuelve es un solo patrón: lo escribes una vez.

## Mezclar

### balance | Haz que todo encaje | 5
- win:mixer :: Cada tira es una pista. Bájalas todas y empieza por la que más importa.
- key:mixer-level :: Esto es lo fuerte que suena. Sube primero la voz o la batería, y el resto alrededor.
- hint:Solo; Alt-click solo with inputs|hint:Solo track (with Alt: the whole group) :: S hace sonar una pista sola. Sirve para encontrar un fallo, nunca para decidir lo fuerte que debe sonar algo.
- win:mixer :: Dos sonidos en el mismo sitio se tapan. Gira uno un poco a la izquierda y el otro a la derecha.
- key:transport :: Ahora escucha muy bajito. Lo que sigues oyendo es lo que está delante.

### effects | Añade un efecto | 3
- hint:Add an effect|key:effect-slot > effects :: Haz clic en un hueco vacío de la tira y elige un efecto: un eco, un compresor, un ecualizador.
- - :: Se abre su ventana. Empieza con un preajuste de la lista de arriba y luego gira una perilla cada vez.
- - :: Escucha con el efecto y luego sin él, al mismo volumen. Quédate con él solo si lo echas de menos.

### ears | ¿Mejor 1 o 2? | 3
- win:mixer :: Haz clic derecho en una tira y elige ¿Mejor 1 o 2? La canción suena y se abre una ventana con dos discos.
- - :: Pulsa lo que está sonando: una voz, una batería, un bajo. Los dos discos se turnan. Suenan igual de fuerte, solo cambia el sonido.
- - :: Pulsa This one bajo el disco que te guste más. Si no notas diferencia, dilo: eso también ayuda.
- - :: Después de doce respuestas te muestra lo que te gusta. Before y After lo comparan con el sonido de antes.

### reverb | Una sala para todos | 4
- win:mixer :: En vez de una reverberación en cada pista, la tiene una sola tira y las demás le mandan el sonido.
- hint:Add more tracks|win:mixer :: Crea aquí una tira nueva y ponle una reverberación.
- key:mixer-send|win:mixer :: Elige una pista y luego haz clic en la flecha debajo de la tira con la reverberación. La perillita de ahí dice cuánto le mandas.
- - :: Lo que está lejos recibe más, y lo que está cerca, menos. Eso solo ya hace que una canción suene profunda.

### duck | Haz sitio al bombo | 3
- win:mixer :: Cuando el bombo y el bajo suenan juntos, uno de los dos tiene que ceder un momento.
- key:mixer-send|win:mixer :: Elige la tira del bombo. Luego haz clic derecho en la flecha de la tira del bajo y elige {Quick Sidechain}.
- key:transport :: Pulsa Reproducir. El bajo da un paso atrás en cada bombo y los dos se oyen claros.

### assistants | Pide ayuda a un asistente | 4
- hint:Mix Assistant|win:mixer :: {Mix Assistant} escucha cada pista y propone niveles, panorámica y un poco de limpieza.
- - :: Es un comienzo, no un juez. Cada fader que mueve lo puedes volver a mover tú, y Ctrl+Z deshace su trabajo.
- key:master-assistant :: Al final, este hace que toda la canción suene tan fuerte y tan llena como las que conoces.
- - :: Compáralo con y sin él al mismo volumen. Más fuerte siempre parece mejor, y muchas veces no lo es.

## En el escenario y con los demás

### karaoke | Canta con Karaoke | 3
- run:Karaoke with Autotune :: Abre el escenario y suelta una canción. AQUILA quita la voz, encuentra la tonalidad y abre tu micrófono.
- - :: Las palabras pasan grandes por el centro. Tu voz vuelve al instante, y afinada si quieres.
- - :: {Just sing} no necesita ninguna canción: pon la música en un teléfono y el escenario te da el micrófono con su eco.

### stems | Separa una canción en sus partes | 4
- hint:New track :: Haz clic en {New track} y elige {Split song}, luego una canción tuya.
- - :: Elige qué partes quieres: voz, batería, bajo y el resto. La primera vez, AQUILA pide descargar el modelo que lo hace.
- win:playlist :: Cada parte es una pista propia. Silencia la voz y tienes la base.
- - :: Para practicar, usa la velocidad y la tonalidad de arriba: más lento, o donde tu voz se sienta cómoda. La canción se queda como está.

### live | Toca en directo | 4
- run:Live... :: Esta es tu pantalla para el escenario. Las teclas tocan el instrumento que habías elegido. Pulsa el signo más y añade otro: ahora suenan juntos.
- - :: Arrastra un extremo de una barra de color encima del teclado. Cada mano puede tener su propio instrumento.
- - :: {+ Sound} crea el siguiente sonido de la canción, y las flechas pasan de uno a otro. Las notas que aún mantienes siguen sonando.
- - :: Los botones redondos de arriba silencian en un instante los micrófonos, la base o todo. Pruébalos antes de necesitarlos.
- - :: Recorre todo el repertorio una vez en casa, con los mismos cables y los mismos altavoces.

### phone | Usa tu teléfono como mando a distancia | 3
- run:Remote... :: Tu teléfono puede iniciar, detener y grabar: va muy bien cuando el micrófono está en otra habitación.
- - :: Actívalo, escanea el código y escribe los seis dígitos en el teléfono. Luego confirma en el ordenador.
- - :: Sin eso no entra nadie, y al apagarlo se acaban todas las sesiones.

### memory | Recupera lo que acabas de tocar | 3
- run:Memory... :: ¿Tocaste algo bueno sin haber pulsado Grabar? Esto guarda para ti los últimos minutos.
- - :: Actívalo una vez. Nada va al disco hasta que tomas un trozo.
- - :: Mueve los tiradores alrededor de la parte buena y se convierte en un bloque de tu canción.

### looks | Haz AQUILA a tu manera | 3
- key:theme :: Elige cómo se ve AQUILA. Nada cambia en tus canciones.
- menu:view :: {Simple mode}, en {View}, esconde lo que una primera canción no necesita. Desactívalo cuando lo quieras todo.
- key:controls :: Cada tecla y cada rueda puede hacer otra cosa. Cambia lo que tus manos esperan.
