# AQUILA Mix Lens Implementation Plan

> **For agentic workers:** Use superpowers:subagent-driven-development or superpowers:executing-plans to implement and verify each task.

**Obiettivo.** Confrontare due tracce su un intervallo della Playlist, ascoltare e applicare Spectral Duck, e offrire la stessa analisi via MCP.

**Architettura.** Una cattura offline post-fader alimenta le misure di Mix Lens. Un'unica configurazione descrive plugin, slot e routing per il render di prova e l'applicazione, mentre mixer e MCP condividono lo stato del lavoro.

**Stack.** Rust, motore offline AQUILA, CLAP stock collegato staticamente, ebur128 e server MCP esistente.

**Specifica.** [AQUILA Mix Lens](../specs/2026-11-30-aquila-mix-lens-design.md)

## Vincoli

- Tracce scelte esplicitamente, una sorgente e una destinazione. Una banda da 35 a 250 Hz.
- Elaborazione locale. Render fuori dal thread audio, con annullamento e controllo di validità del progetto.
- Compensazione del volume confinata all'ascolto. Taglio suggerito fino a 3 dB.
- Un Undo per effetto e routing. Il client MCP presenta la proposta e l'utente la applica nell'app.

## Punti di revisione

- Due tracce occupano la stessa banda in momenti diversi. Nessuna proposta.
- Un kick stereo in opposizione di fase attiva comunque il detector.
- Un send audio già attivo e i sidechain esistenti mantengono le proprie impostazioni.
- Un cambio di routing dopo il render rende inutilizzabile anche una proposta già pronta.
- Un'anteprima molto più quieta compensa il volume con margine per evitare clipping.

## 1. Analisi per bande

**File.** `crates/os-dsp/src/mix_lens.rs` e il relativo export in `lib.rs`.

- [ ] Aggiungere test con tono a 80 Hz simultaneo sulle due tracce, tono alternato, silenzio, segnali fuori banda, ingresso non finito e stereo in opposizione di fase. Attesi banda intorno a 80 Hz per il primo e l'ultimo caso, nessuna proposta per gli altri segnali validi ed errore per campioni non finiti.
- [ ] Eseguire `cargo test -p os-dsp mix_lens` e confermare il fallimento prima dell'implementazione.
- [ ] Implementare `BandAnalysis::new(rate: u32)`, `feed(&mut self, source: &[f32], target: &[f32])` e `finish(self)`. Il risultato restituisce un report per banda e un candidato facoltativo con frequenza centrale e larghezza. Accumulare energia L/R e confrontare finestre allineate sulle due tracce. Testare che suddividere gli stessi frame in blocchi diversi produca lo stesso risultato.
- [ ] Rieseguire i test. Registrare unità, soglie e motivi di assenza di una proposta nel modulo.

## 2. Spectral Duck stock

**File.** `plugins/ml-spectral-duck/`, workspace `Cargo.toml`, catalogo stock e dipendenze di `crates/os-app`.

- [ ] Scrivere i test per pass-through senza sidechain, attivazione con tono in banda, lieve variazione fuori banda, limite a regime di 3 dB con la configurazione suggerita, attacco/rilascio, reset e ripristino dei parametri. Eseguire i test prima del DSP.
- [ ] Implementare layout CLAP stereo con una porta ausiliaria stereo. Usare `crates/os-plugkit`, il pattern di registrazione di `plugins/ml-de-esser` e il layout del limiter per la porta ausiliaria. Il detector filtrato combina l'energia dei due canali e controlla un filtro a campana smussato. Esporre frequenza, larghezza, soglia, attenuazione, attacco e rilascio con identificatori persistenti.
- [ ] Verificare il plugin con `cargo test -p ml-spectral-duck` e verificare dal picker di AQUILA un inserimento manuale con parametri modificabili.

## 3. Render, proposta e applicazione

**File.** `crates/os-app/src/mix_lens/`, `mix_assistant.rs`, `quick_sidechain.rs` e i punti di integrazione con mixer e cronologia.

- [ ] Scrivere test per intervallo selezionato, preview con audio allineato, abbinamento del volume con margine al true peak, send audio esistente, rinumerazione delle porte, loop, catena piena, Undo/Redo e riapertura.
- [ ] Estendere il render offline del Mix Assistant con un osservatore delle finestre post-fader, senza cambiare i suoi risultati esistenti. Conservare solo l'audio necessario per l'ascolto della banda e per il confronto del master. Usare la stessa posizione temporale e lo stesso tratto per A e B.
- [ ] Costruire `DuckProposal` con identità del progetto e delle tracce, intervallo, slot, porte e parametri. Validare capacità, blocchi e routing prima della preview e di nuovo prima dell'applicazione. Applicare la stessa proposta a una copia offline e al progetto con il percorso di cronologia del mixer. Quando serve un nuovo send, impostarlo solo sidechain; quando il send esiste, conservarne il livello. Mantenere l'effetto e il routing nella stessa operazione di cronologia.
- [ ] Eseguire `cargo test -p os-app --lib mix_lens`, i test del Mix Assistant e `cargo test -p os-app --lib quick_sidechain`.

## 4. Entrata dal mixer

**File.** `crates/os-app/src/mix_lens/`, `mixer.rs`, `dialog.rs`, `app.rs`.

- [ ] Scrivere un test dal comando del mixer alla selezione, alla proposta e all'applicazione. Coprire annullamento durante il render, assenza di suggerimento e invalidazione dopo cambio di routing. Verificare che non appaia Apply prima di una preview valida.
- [ ] Aggiungere il comando Mix Lens al mixer e collegarlo a una form che acquisisce sorgente, destinazione e selezione della Playlist. Riutilizzare il player A/B del Mix Assistant e offrire ascolto alternato delle due tracce filtrate. Rilasciare risorse di ascolto e lavoro alla chiusura.
- [ ] Eseguire i test del modulo e fare una prova da mixer su macOS con un progetto reale disponibile.

## 5. MCP e verifica finale

**File.** `crates/os-app/src/ai_commands.rs`, `ai_control.rs`, `mix_lens/`, `docs/ai-control.md`.

- [ ] Scrivere test MCP per sessione approvata, input errato, polling durante il lavoro, risultato pronto, scadenza, revoca e cambio di progetto.
- [ ] Esporre `lemon_mix_lens` con operazioni `analyze`, `status` e `present`. `analyze` valida tracce e intervallo in tick e restituisce un identificatore immediatamente. `status` restituisce stato, misure e proposta senza PCM o percorsi. `present` apre il risultato nell'app se la richiesta appartiene alla sessione ed è ancora valida. La UI conserva l'unico punto di applicazione.
- [ ] Eseguire `cargo test -p os-app --lib ai_control` e i test mirati precedenti. Verificare che il client locale possa avviare, leggere e mostrare una proposta sullo stesso progetto del test da mixer.
- [ ] Eseguire `cargo test --workspace` e `git diff --check`. Rilevare la copertura sui moduli modificati (obiettivo almeno 80%) ed eseguire le verifiche Windows e Linux prima di una release.

## Scelte emerse in implementazione

- La selezione dura fino a 30 secondi e termina entro i primi 15 minuti del brano. Anteprima e misure coprono lo stesso tratto, inclusi i passaggi in cui la sovrapposizione arriva tardi.
- L'analisi usa finestre Hann di 125 ms su bande di un terzo d'ottava. Una banda deve risultare attiva su entrambe le tracce in almeno due finestre, con una coincidenza di almeno il 25% rispetto alla traccia più intermittente.
- L'applicazione ricalcola il routing sulla copia fresca del mixer e risolve il plugin tramite l'identità CLAP. Una catena vuota può essere attivata con il nuovo effetto. Una catena esistente bypassata richiede l'attivazione esplicita dal mixer.
- Per un nuovo collegamento, le porte dei wrapper vengono riassegnate mantenendo le stesse sorgenti. I casi in cui il collegamento sposterebbe un ingresso nativo, un'uscita di Stereo Shaper o attiverebbe un ingresso già configurato ma scollegato vengono rifiutati.
