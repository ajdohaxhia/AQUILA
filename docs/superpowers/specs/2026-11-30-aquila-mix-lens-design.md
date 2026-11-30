# AQUILA Mix Lens

## Prima versione

AQUILA aiuta chi mixa a trovare e ascoltare la sovrapposizione tra kick e basso in un passaggio. La stessa analisi alimenta il mixer e il client MCP. Spectral Duck è disponibile anche direttamente nel picker degli effetti.

Dal mixer si scelgono due tracce e un intervallo della Playlist. La traccia sorgente attiva il sidechain e la destinazione riceve l'effetto. Mix Lens evidenzia una banda condivisa se entrambi i segnali hanno energia sufficiente nello stesso intervallo temporale. Si può ascoltare quella banda passando da sorgente a destinazione e confrontare il master originale con la proposta allo stesso livello percepito. Si può quindi applicare la proposta, ripetere l'analisi o chiudere.

Il primo caso è kick e basso. Le tracce vengono scelte esplicitamente e possono avere qualunque nome. L'analisi resta locale. Riconoscimento automatico degli strumenti, analisi di tutte le tracce e confronto con brani di riferimento sono fuori dal primo rilascio.

## Approcci

- **Flusso completo per una coppia, scelto.** Analisi, DSP, anteprima e MCP condividono lo stesso risultato. Si può verificare su un progetto reale se la misura porta a una correzione sensata.
- **Plugin autonomo come prima consegna.** Permette di rifinire subito il DSP e l'editor. Il confronto tra il dato misurato e quello che si sente arriva con il collegamento successivo a Mix Lens.

## Analisi e ascolto

Riutilizzare il render offline e la cattura per traccia del Mix Assistant. Misurare l'energia stereo per bande su finestre temporali allineate, evitando che segnali presenti in momenti diversi risultino sovrapposti. Misurare e indicare l'uscita post-fader di ciascun insert, il punto già esposto dalla cattura del motore. L'energia condivisa è un indizio da verificare con l'ascolto. Nella prima versione si cerca una banda utile in basso, tra 35 e 250 Hz. Con audio silenzioso, dati insufficienti o scarsa sovrapposizione, mostrare l'esito senza proporre un effetto.

L'anteprima usa la stessa sezione del master per A e B, con compensazione di loudness solo nel player e margine sufficiente a evitare clipping. La prova deve usare lo stesso effetto, posizione e routing che saranno applicati. Render e misure avvengono fuori dal thread audio, con annullamento. Se il progetto cambia durante il lavoro, scartare il risultato obsoleto prima di ascoltare o applicare.

## Spectral Duck

Effetto stock stereo con ingresso sidechain esterno. Il detector misura la sorgente nella banda scelta, combina l'energia dei due canali e usa un unico inviluppo per modulare lo stesso taglio a campana sui due canali della destinazione. Esporre frequenza, larghezza di banda, soglia, attenuazione massima, attacco e rilascio. Senza un segnale sidechain valido l'effetto resta neutro. Il DSP lavora con memoria preallocata, parametri smussati e stato persistente versionato. La proposta usa un taglio iniziale conservativo fino a 3 dB e si può modificare aprendo il plugin.

Applicare l'effetto in coda alla catena della destinazione con un unico Undo per slot e routing. Riutilizzare le convenzioni del sidechain esistente per porte, instradamento e salvataggio. Se esiste già un collegamento tra le tracce, conservare il livello audio e le assegnazioni esistenti. Per catena piena, loop, tracce bloccate o routing incompatibile, mostrare il motivo senza modificare il progetto.

## MCP

Estendere il server locale già presente in AQUILA con analisi, lettura dello stato della richiesta e presentazione della proposta nell'app. Usare il sistema di approvazione già attivo. Il client invia identificatori di traccia e intervallo e riceve stato, banda, misure e impostazioni proposte. Le richieste lunghe restituiscono un identificatore subito. Il risultato non contiene audio, file o credenziali. L'utente ascolta e applica dall'app con la stessa azione usata da Mix Lens.

## Verifica

- Test DSP con segnali sintetici per neutralità senza trigger, attenuazione limitata, frequenze fuori banda, attacco e rilascio, salvataggio e caricamento.
- Test di analisi con energia coincidente, alternata e silenzio. Confronto a parità di intervallo, allineamento e loudness.
- Test d'integrazione per inserimento in coda, conservazione del send esistente, rifiuto di loop e catena piena, Undo/Redo e riapertura di un progetto.
- Test MCP per autorizzazione, richieste non valide, stato, scadenza e invalidazione dopo un cambio di progetto.
- Prova da mixer con un brano reale su macOS, seguita dalle verifiche multipiattaforma previste dal repository prima di una release.

Scegliere durante l'implementazione dimensione delle finestre, soglie di confidenza, topologia del filtro, dettagli del registro delle richieste e posizione del comando nel mixer. Le scelte devono rispettare i criteri sopra e risultare verificabili con test ripetibili.
