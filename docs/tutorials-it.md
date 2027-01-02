<!-- I tutorial dentro AQUILA, con gli stessi passi e gli stessi {nomi} di tutorials.md. Come si legge una riga: crates/os-app/src/help/tour.rs. -->

## Comincia da qui

### first-beat | Il tuo primo beat | 5
- win:playlist > channels :: Una canzone nuova chiede come cominciare. Scegli {Drums}: compare una traccia con una batteria. Non ci sono le schede? Clicca prima {New track}.
- win:rack :: Qui ci sono cassa, rullante e piatto. Ogni riga è un suono, ogni quadratino un momento. Sedici quadratini fanno una battuta.
- key:rack-steps > notes :: Accendi il primo quadratino di Kick. Quattro quadratini fanno un tempo.
- key:rack-step-1-5|key:rack-steps > notes 3 :: Adesso i suoi quadratini 5, 9 e 13: una cassa su ogni tempo.
- key:transport > plays :: Premi Play, o la barra spaziatrice. Il beat gira mentre lo cambi.
- key:rack-step-2-5|key:rack-steps > notes 4 :: Metti Snare su 5 e 13, poi Hat un quadratino sì e uno no. Non si rompe niente: Ctrl+Z riprende ogni passo.
- key:transport > stops :: La barra spaziatrice lo ferma. È un beat, ed è tuo.

### first-song | Da un beat a una canzone | 5
- win:playlist :: Questa è tutta la canzone, da sinistra a destra. Ogni riga è una traccia, e ogni blocco suona quello che ha dentro.
- win:playlist > clips :: Clicca un blocco e premi Ctrl+B: ce n'è un altro subito dopo. I blocchi si trascinano, e si allungano tirando il bordo.
- hint:New track > channels :: Clicca {New track} e scegli {Instrument}. Un basso o un pianoforte sta bene con un beat.
- key:piano-notes|win:piano > notes 4 :: Le sue note si scrivono qui. Cliccane qualcuna nella griglia, poi la barra spaziatrice le fa sentire col beat.
- win:playlist > edits :: Trascina il blocco nuovo più a destra, così entra dopo. Una canzone vive di quello che arriva e se ne va.
- menu:file :: Apri {File} e scegli {Save}. Salva spesso.

### find | Trovare tutto in AQUILA | 2
- hint:Search functions (Ctrl+Shift+F) :: Non serve ricordare dove sta una cosa. Clicca la lente, o premi Ctrl+Shift+F, e scrivi cosa vuoi fare.
- - :: Le parole valgono in inglese e nella tua lingua, in qualsiasi ordine: riverbero, dividi, metronomo. Invio lo fa subito.
- key:browser|win:browser :: Qui di lato ci sono i tuoi suoni, gli strumenti e gli effetti. Cerca in alto, poi trascina nella canzone quello che ti piace.
- menu:help :: Fermati col mouse su un comando e ti dice cosa fa. Tutta la guida è sotto {Help}, e non serve internet.

### export | Mandare la canzone a qualcuno | 3
- menu:file :: Apri {File} e scegli {Export audio...}.
- - :: {Easy} ti dà un MP3 per i messaggi e un WAV a 24 bit per tutto il resto. Scegline uno, o tutti e due.
- - :: AQUILA scrive la canzone intera, più in fretta di quanto suona.
- - :: Ascoltala una volta dal telefono. Quello che lì non si sente, non lo sentirà quasi nessuno.

## Registrare

### sound-card | Collegare casse e microfono | 4
- key:audio-device :: Scegli qui con cosa ascolti: cuffie, casse o una scheda audio.
- key:audio-buffer :: Questo è il ritardo. Piccolo per suonare e cantare, più grande se senti scricchiolii.
- key:midi :: Una tastiera col cavo USB compare in questa pagina. Accendila, e premi un tasto per provarla.
- - :: Tutto qui. AQUILA se lo ricorda per la prossima volta.

### record-voice | Registrare la voce | 5
- hint:New track > tracks :: Clicca {New track} e scegli {Record}. Nella lista che si apre, scegli l'ingresso del microfono.
- hint:Arm this track for recording, then press Play. Right-click to choose an audio input.|win:playlist :: La R rossa dice che la traccia è pronta. Parla: il livello deve muoversi, senza mai arrivare in fondo.
- hint:Recording lead-in (Ctrl+P) - right-click for count-in or pre-roll :: Con questo acceso AQUILA conta prima di registrare, così entri a tempo.
- key:transport > plays :: Metti le cuffie, così il microfono non sente la canzone. Premi Play, e canta.
- key:transport > stops :: La barra spaziatrice ferma. Quello che hai cantato è un blocco sulla traccia.
- win:playlist :: Non ti convince? Torna all'inizio e cantala ancora. Le prove restano tutte, e le parti migliori le scegli dopo.

### best-takes | Scegliere il meglio fra più prove | 4
- key:track-menu|win:playlist :: Clic destro sulla testa della traccia, poi {Clips and takes} e {Create take lanes / comp}.
- key:comp|win:playlist :: Premi G per lo strumento di comping, e trascina sopra la parte che ti piace di più in ogni prova.
- win:playlist :: Le parti scelte fanno una voce sola. Ascolta i punti di unione, e spostali dove respiri.
- - :: Le altre prove restano sotto. Puoi cambiare idea anche fra un anno.

### tune-voice | Intonare una voce | 4
- key:vocal|win:playlist :: Una traccia con una voce ha un piccolo microfono. Cliccalo, e le note che hai cantato si aprono sotto la traccia.
- - :: Ogni blocco è una tua nota. Trascinalo su o giù sulla riga giusta.
- - :: {Correct} le porta tutte nella tonalità della canzone. Un po' meno di tutto suona più umano.
- - :: La registrazione non cambia mai. Spegni l'intonazione e la tua voce è com'era.

### keyboard | Suonare uno strumento e registrarlo | 4
- hint:New track > channels :: Clicca {New track}, scegli {Instrument}, e prendi quello che ti va di suonare.
- run:Computer MIDI keyboard :: Suonalo con una tastiera MIDI. Se non ce l'hai, accendi questo e le lettere del computer suonano le note.
- key:record :: Finché questo pulsante è rosso, le note che suoni restano. Uno strumento nuovo lo accende da solo.
- key:transport > plays :: Premi Play e suona insieme. La barra spaziatrice ferma.
- key:piano-notes|win:piano :: Ecco quello che hai suonato. Trascina una nota sbagliata sulla riga giusta. {Apply}, sotto {Quantize}, mette a tempo quelle in ritardo.

## Scrivere

### melody | Disegnare una melodia | 5
- win:piano :: Le note acute stanno in alto, quelle gravi in basso, e il tempo va verso destra.
- key:piano-notes > notes 3 :: Clicca nella griglia per mettere una nota. Trascinala per spostarla, e tira il bordo per allungarla.
- key:transport > plays :: Premi Play e scrivi mentre gira. È il modo più rapido per sentire cosa ci sta bene.
- hint:Choose piano roll key & hint:Choose piano roll scale & hint:Shows which rows belong to the scale|key:chords :: Non sai quali note stanno bene insieme? Scegli qui tonalità e scala, e spunta {Highlight it}: le righe giuste sono più chiare.
- key:piano-expression :: Le barre in basso sono la forza di ogni nota. Un po' diverse fra loro sembrano suonate da una mano.

### chords | Accordi senza teoria | 4
- key:chords :: Questo apre una pagina con tutti gli accordi della tua tonalità. Alt+P fa lo stesso.
- - :: Clicca un cartellino per scegliere un accordo, e ascoltalo. Mettine tre o quattro in fila.
- - :: Suona la bozza con la canzone mentre la cambi. Non c'è ancora niente di scritto.
- - :: {Insert notes} mette gli accordi nel piano roll come note normali, che puoi spostare.

### chop | Tagliare un campione | 4
- key:browser|win:browser :: Trova un loop o un pezzo di un disco, e trascinalo nella canzone.
- win:playlist :: Clic destro, poi {Time / stretching} e {Slice at transients…}. AQUILA trova ogni colpo.
- win:playlist :: Ogni pezzo adesso è un blocco a sé. Spostali, toglini qualcuno, suonali in un altro ordine.
- - :: Per suonare i pezzi con la tastiera, scegli {Audio processing} e {Send source to ML Chop}: ogni pezzo ha il suo tasto.

### loop-tempo | Un loop alla velocità giusta | 3
- win:playlist :: Il primo loop che butti in una canzone nuova le dà velocità e tonalità.
- key:stretch :: Con questo acceso, tira il bordo di un loop e si allunga senza cambiare nota.
- win:playlist :: {Detect tempo and key}, col clic destro su un loop, dice cosa ha trovato. {Fit to the song} fa il resto.

### players | Farsi accompagnare | 4
- key:track-menu|win:playlist :: Clic destro sulla testa di una traccia, poi {ML Arranger} e {Add drummer}. Il batterista segue quello che c'è.
- - :: C'è anche chi suona il basso, le tastiere, il sintetizzatore e la chitarra. Seguono i tuoi accordi.
- hint:Open Arranger generator :: Questa è la loro stanza: scegli uno stile, sposta le sezioni, e disegna quanta energia ha ognuna.
- - :: Quello che suonano sono note normali. Cambiale, o dagli un altro suono.

### stuck | Quando non sai come andare avanti | 3
- run:What now? :: Guarda la tua canzone e mette tre idee sul tavolo. Prima viene quello che manca. In una canzone vuota sono modi per cominciare.
- - :: Clicca su un’idea per sentirla, poi confronta {With it} e {Without it}. Hanno lo stesso volume, così decidono solo le tue orecchie.
- - :: {Keep it} la mette nella tua canzone, e tre idee nuove nascono da quello che c’è adesso. Un solo Annulla la toglie di nuovo.
- - :: Hai preso la strada sbagliata? {Hear how it was…} è nello stesso menu della Playlist: lì senti la canzone com’era, e riprendi quello che era meglio.

### study | Impara da una canzone che ti piace | 4
- run:How is it made?… :: Scegli una canzone dal tuo disco. AQUILA la ascolta e mostra le sue parti, quelle uguali dello stesso colore.
- - :: Clicca su una parte per sentirla. La linea mostra quanto è piena ogni battuta: ascolta che cosa succede subito prima del ritornello.
- - :: Sotto vedi quando entrano i bassi, il ritmo, i medi e gli alti. Poche canzoni cominciano con tutto insieme.
- - :: {Lay its plan in the Playlist} scrive le sue parti sopra le tue battute, con blocchi vuoti da riempire. Quello che ritorna è un pattern solo: lo scrivi una volta.

## Mixare

### balance | Far stare tutto insieme | 5
- win:mixer :: Ogni striscia è una traccia. Abbassale tutte, e comincia da quella che conta di più.
- key:mixer-level :: Questo è il volume. Alza prima la voce o la batteria, e il resto intorno.
- hint:Solo; Alt-click solo with inputs|hint:Solo track (with Alt: the whole group) :: S fa suonare una traccia da sola. Serve a trovare un difetto, mai a decidere il volume.
- win:mixer :: Due suoni nello stesso posto si coprono. Sposta uno un po' a sinistra, e l'altro a destra.
- key:transport :: Adesso ascolta pianissimo. Quello che senti ancora è quello che sta davanti.

### effects | Aggiungere un effetto | 3
- hint:Add an effect|key:effect-slot > effects :: Clicca un posto vuoto sulla striscia e scegli un effetto: un eco, un compressore, un equalizzatore.
- - :: Si apre la sua finestra. Parti da un preset nella lista in alto, poi gira una manopola alla volta.
- - :: Ascolta con l'effetto e poi senza, allo stesso volume. Tienilo solo se ti manca.

### ears | Meglio 1 o 2? | 3
- win:mixer :: Fai clic destro su una striscia e scegli Meglio 1 o 2? La canzone parte, e si apre una finestra con due dischi.
- - :: Premi quello che sta suonando: una voce, una batteria, un basso. I due dischi si alternano. Hanno lo stesso volume, cambia solo il suono.
- - :: Premi This one sotto il disco che ti piace di più. Se non senti differenza dillo: serve anche quello.
- - :: Dopo dodici risposte ti mostra che cosa ti piace. Before e After lo confrontano con il suono di prima.

### reverb | Una stanza per tutti | 4
- win:mixer :: Invece di un riverbero su ogni traccia, lo ha una striscia sola, e le altre le mandano il suono.
- hint:Add more tracks|win:mixer :: Crea qui una striscia nuova, e mettici un riverbero.
- key:mixer-send|win:mixer :: Scegli una traccia, poi clicca la freccia sotto la striscia col riverbero. La manopolina lì è quanto ne va.
- - :: Quello che è lontano ne prende di più, quello che è vicino di meno. Basta questo a dare profondità.

### duck | Fare spazio alla cassa | 3
- win:mixer :: Quando cassa e basso suonano insieme, uno dei due deve cedere per un attimo.
- key:mixer-send|win:mixer :: Scegli la striscia della cassa. Poi clic destro sulla freccia sotto il basso e scegli {Quick Sidechain}.
- key:transport :: Premi Play. Il basso fa un passo indietro a ogni cassa, e si sentono bene tutti e due.

### assistants | Chiedere a un assistente | 4
- hint:Mix Assistant|win:mixer :: {Mix Assistant} ascolta ogni traccia e propone volumi, posti e un po' di pulizia.
- - :: È un inizio, non un giudice. Ogni cursore che sposta lo puoi rispostare, e Ctrl+Z riprende il suo lavoro.
- key:master-assistant :: Alla fine questo rende la canzone forte e piena come quelle che conosci.
- - :: Confronta con e senza, allo stesso volume. Più forte sembra sempre meglio, e spesso non lo è.

## Sul palco e con gli altri

### karaoke | Cantare col Karaoke | 3
- run:Karaoke with Autotune :: Apri il palco e buttaci sopra una canzone. AQUILA toglie chi canta, trova la tonalità e apre il microfono.
- - :: Le parole scorrono grandi nel mezzo. La tua voce torna subito, e intonata se vuoi.
- - :: {Just sing} non ha bisogno di una canzone: metti la musica dal telefono, e il palco ti dà il microfono col suo eco.

### stems | Dividere una canzone in parti | 4
- hint:New track :: Clicca {New track} e scegli {Split song}, poi una tua canzone.
- - :: Scegli le parti che vuoi: voce, batteria, basso e il resto. La prima volta AQUILA chiede di scaricare il modello che lo fa.
- win:playlist :: Ogni parte è una traccia a sé. Spegni la voce e hai la base.
- - :: Per studiare usa velocità e tonalità, in alto: più piano, o dove la tua voce sta comoda. La canzone resta com'è.

### live | Suonare dal vivo | 4
- run:Live... :: Questo è il tuo schermo per il palco. I tasti suonano lo strumento che avevi scelto. Premi il più e aggiungine un altro: adesso suonano insieme.
- - :: Trascina un estremo di una barra colorata sopra la tastiera. Ogni mano può avere uno strumento suo.
- - :: {+ Sound} fa il suono dopo della canzone, e con le frecce si passa dall'uno all'altro. Le note che tieni premute continuano.
- - :: I pulsanti rotondi in alto spengono in un attimo i microfoni, la base o tutto. Provali prima di averne bisogno.
- - :: Rifai tutta la scaletta una volta a casa, con gli stessi cavi e le stesse casse.

### phone | Il telefono come telecomando | 3
- run:Remote... :: Il telefono può avviare, fermare e registrare: comodo quando il microfono è in un'altra stanza.
- - :: Accendilo, inquadra il codice, e scrivi le sei cifre sul telefono. Poi conferma sul computer.
- - :: Senza conferma non entra nessuno, e spegnendolo finiscono tutte le sessioni.

### memory | Ritrovare quello che hai appena suonato | 3
- run:Memory... :: Hai suonato qualcosa di bello senza premere Record? Questa tiene per te gli ultimi minuti.
- - :: Accendila una volta. Sul disco non va niente finché non prendi un pezzo.
- - :: Stringi le maniglie intorno alla parte bella, e diventa un blocco nella canzone.

### looks | AQUILA a modo tuo | 3
- key:theme :: Scegli come si presenta AQUILA. Nelle tue canzoni non cambia niente.
- menu:view :: {Simple mode}, in {View}, nasconde quello che a una prima canzone non serve. Spegnila quando vuoi tutto.
- key:controls :: Ogni tasto e ogni rotella può fare altro. Cambia quello che le tue mani si aspettano.
