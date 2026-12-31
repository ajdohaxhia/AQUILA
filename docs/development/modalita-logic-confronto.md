# Modalità Studio di AQUILA, Logic Pro e FL Studio — confronto e correzioni

Data: 31/12/2026. Branch `lavoro/01-3`, base `ea708a69` del giro 1 (+ commit di questo giro, vedi fondo).

## Che cos'è la «modalità Logic» di AQUILA nel codice

Nel codice non esiste un'opzione chiamata «Logic»: la modalità che l'owner chiama Logic è la skin/comportamento
**Studio** (`os_theme::Design::Lemon`; `Design::Lemon.name() == "Studio"`, `Design::Citrus.name() == "Console"`).
Nella cartella utente la scelta sta in `aquila-design.txt` (chiave `Lemon` o `Citrus`; `KEPT_DESIGN`/`saved_design()`/
`save_design()` in `crates/os-app/src/app.rs`), si sceglie in Impostazioni ▸ Aspetto/Tema ▸ Skin (o `--design studio` /
`--design console` sulla riga di comando per gli screenshot) e viene riapplicata all'avvio; la modalità standard
FL/Console è `Design::Citrus`/«Console» (chiamata anche `classic` da `Design::parse`). In produzione, senza file salvato,
la skin predefinita è Studio (`saved_design()`); nelle prove automatiche è Console (`cfg!(test)`).
`App::paint` copia lo stato in `State::studio` (`self.state.studio = self.studio_skin()`); molte schermate leggono
`state.studio`, quindi la skin caricata al primo fotogramma decide anche i rami funzionali (non solo il colore).

Che cosa cambia davvero in Studio (`state.studio` / `studio_skin()`), per file:

- **Trasporto/registrazione**: `record.rs::play_counted_if_armed` (conteggio su Play semplice in SONG — corretto in
  questo giro, vedi sotto), `playlist_tracks.rs`/`attached_mixer.rs` etichette R/M/S, `record.rs` disegno del pulsante Record.
- **Playlist**: `playlist_tools.rs` (in Studio il tool Select mostra il cursore di ridimensionamento sui bordi delle clip);
  `views/playlist.rs`, `views/playlist/studio.rs` (barra, righello, testine con volume/pan/meter, colori, tooltip, menu);
  `views/menus.rs` (in Studio le voci di menu che non si possono usare vengono **nascoste**, non solo ingrigite).
- **Finestra principale/barra**: `views/control_bar.rs`, `views/toolbar.rs`, `views/mod.rs` (altezze, larghezze browser,
  pannelli, cornice), `new_tracks.rs` (scheda di avvio), `tips.rs`, `plugin_picker.rs` (categorie e ordinamento).
- **Mixer**: `views/mixer.rs`, `views/mixer/studio.rs`, `views/mixer/clean.rs` (testine Clean Modern, fader, pan, meter,
  insert), `mixer.rs` / `prefs.rs` (stile del mixer e visibilità in Studio), `send_to_mixer.rs`.
- **Channel Rack/editor**: `views/rack.rs`, `views/rack/studio.rs`, `views/rack/sequencer.rs`, `views/piano.rs`,
  `piano/studio.rs` (tastiera, note, inspector, toolbar), `views/browser.rs`/`browser/library.rs`.
- **Altro**: `warp.rs`, `export_form.rs`, `stem_separation.rs`, `stage.rs`, `command_search.rs`,
  `views/settings.rs`, `views/settings/appearance.rs`, `views/strum.rs`, `views/tapper.rs`.

Le funzioni di Lemon Studio (unisce il codice Lemon: undo/redo, toolbox, piano roll, mixer, browser, righello, timer,
menu, ecc.) restano in gran parte le stesse in entrambe le skin; la skin Studio ne cambia disegno, layout, alcune
etichette e alcuni rami funzionali elencati sopra. Tutto ciò che non è in quei rami è condiviso con Console.

## Riferimento e metodo

- **Logic Pro per Mac 13.0** (bundle `/Applications/Logic Pro.app`, `CFBundleShortVersionString` 13.0, build 7801),
  su macOS 27.4 (build 26D5036l). Sessione **isolata**: avviato con `CFFIXED_USER_HOME`/`HOME` in una cartella
  temporanea (poi rimossa), progetto «Untitled» non salvato e chiuso con «Don't Save»; nessun progetto o preferenza
  reale dell'owner toccato. Guide Apple: *Logic Pro User Guide for Mac* 13.0 (online; è la versione selezionabile
  anche per 12.3/12.2/12.0/11.x) e *Logic Pro for Mac release notes*.
- **FL Studio 2026.2 per Mac** (Image-Line, `/Applications/FL Studio 2026.app`, `CFBundleShortVersionString`
  `26.2.0.5708`), manuale online Image-Line aggiornato a FL Studio 2026/2026.2 (versione 2026 pubblicata il 7 luglio
  2026; 2026.2 il 1° dicembre 2026). Sessione **isolata** del 31/12/2026: avvio con `CFFIXED_USER_HOME`/`HOME` in
  `/tmp/fl-isolata2.*` (poi rimossa); prima dell'avvio nessun processo FL era in esecuzione; l'unico processo
  dell'istanza isolata (PID 46899) è stato chiuso con `kill` e la cartella temporanea rimossa. Modalità **trial**,
  progetto nuovo predefinito (808 Kick, 808 Clap, 808 HiHat, 808 Snare, 808 Astromonic; Pattern 1; Mixer con Master e
  Insert), interfaccia inglese, layout tastiera Mac predefinito, finestra 1710×1009 punti (schermate 1708×1008).
  Computer Use ha chiesto l'approvazione dell'owner (la richiesta è comparsa e l'accesso è stato concesso); input in
  primo piano con `useSystemInput` quando necessario. **Limite diretto**: Cmd+T e Ctrl+T inviati via input sintetico
  hanno suonato note invece di cambiare la tastiera per note; la voce di menu *Options > Typing keyboard to piano* è
  stata disattivata con l'azione accessibilità `AXPress` e la prova è proseguita. Il progetto di prova non è stato
  salvato; nessun file o profilo reale dell'owner è stato toccato.
- **FL Studio, fonti online**: manuale ufficiale
  `https://www.image-line.com/fl-studio-learning-content/fl-studio-online-manual/html/basics_shortcuts.htm`
  (tastiera e mouse, Windows vs Mac: Ctrl = Cmd, Alt = Opt), `.../playlist.htm`, `.../pianoroll.htm`,
  `.../channelrack.htm`, `.../mixer.htm`, `.../basics_workflow.htm`, `.../basics_new.htm`; note di versione
  `https://www.image-line.com/fl-studio/release` e `/releases`. La rete diretta del Mac non raggiunge
  `www.image-line.com` (curl e web_fetch rifiutati): i fatti del manuale vengono dalle schede di ricerca del manuale
  ufficiale, non da una lettura pagina per pagina. Video: traccia ufficiale 2026.2 `https://youtu.be/Z8RNuIRDR_4`
  (link dalla discussione Image-Line; non visionato); corso italiano «FL Studio 2026 Completo - Dalla A alla Z più
  IA» aggiornato novembre 2026 (Udemy), lezioni Channel Rack 7:55 e Piano Roll 10:00 (durate dall'indice, non
  visionato); «21 FL Studio Tipps, die ich viel zu spät entdeckt habe!» `https://www.youtube.com/watch?v=yyLjyGw6uGU`
  con capitoli Tipp 2 Track Mode 1:05, Tipp 14 Auto-Routing Ctrl+L, Tipp 16 6:12 (versione dell'autore non
  verificata). Per Logic restano validi i minuti/secondi del giro 1: The Blind Logic Pro, 16/11/2026
  `https://www.youtube.com/watch?v=AxulE-N0Ym4` (Inspector/Library/Key Commands 1:09, Link/Replace 2:59, audio tracks
  15:45, Copy loops 25:00, Favorites 27:58, Add loops 34:08, Sound Library 47:32, layout 52:39); Roadmap
  `https://www.youtube.com/live/Rp4cGZZ25hA` (mixing 55:06, EQ 57:50, versione non verificata 13); tutorial giapponese
  `https://www.youtube.com/watch?v=LUdsox8gT4c` (Piano Roll 16:43, divisioni 40:12, versione non verificata).
- **AQUILA**: sorgenti del branch `lavoro/01-3` (base `b301b1f7` del giro 1) e app installata `/Applications/AQUILA.app`
  versione 2027.1.1 usata *solo* per le schermate offscreen (`--screenshot`, profilo `OPENSTUDIO_USER_DIR` temporaneo;
  lingua italiana di sistema, layout tastiera del Mac non modificato, finestra 1920×1080 logici a scala 1,00).
  Le prove automatiche girano sul branch (compilazione `strumenti/giro.sh`).
- **Direttamente provato in Logic Pro 13.0** (non solo letto): avvio/creazione traccia dalla scheda «Create New Track»
  (traccia Audio 1 creata), `C` → pulsante Cycle acceso in giallo e barra del ciclo gialla nel righello;
  `X` → Mixer mostrato in basso con viste `Single / Tracks / All`, pulsanti di tipo canale `Audio/Inst/MIDI/…`,
  `Sends on Faders: Off`. `K` è stato premuto ma l'effetto visivo (click) non è stato isolato con certezza: quanto
  segue su K viene dal manuale. Nella seconda sessione isolata del giro 2: `P` senza selezione apre il Piano Roll
  vuoto («No Regions selected») sotto la Playlist; `P` di nuovo lo chiude; `B` nasconde il Browser e `B` di nuovo lo
  mostra mantenendo il Piano Roll; registrata una regione MIDI con Play Surface (`Cmd+K`) e `P` con regione
  selezionata apre il Piano Roll con le note; `T` premuto ma il menu strumenti non è stato catturato negli screenshot
  (comportamento dal manuale). Evidenze `logic-pro-13/05-P-no-selection-piano-roll-empty.webp` … `09-B-shows-browser-again.webp`.
- **Solo documentato (manuale Apple 13.0)**: gli altri comandi e gesti della tabella. **Non verificato**: suono
  reale, audio hardware, MIDI hardware, libreria suoni di Logic (non scaricata nella sessione isolata), plugin di
  Logic, progetto completo dall'inizio alla fine; le voci «da verificare» sono segnate.
- Fonti (tutte URLs `support.apple.com/guide/logicpro/<slug>/13.0/mac/27`, salvo indicazione):
  `lgcpe9cc403a` Main window interface; `lgcpe9cc3f60` Tracks area interface; `lgcpe9cc3b1d` Inspector interface;
  `lgcpe9cc43f6` Mixer interface; `lgcpe9cc40af` Browser interface; `lgcp9b92f74c` Tools overview;
  `lgcp5b365bf4` Assign tools; `lgcp8b7459e4` Common tools; `lgcp1dbd67ab` Undo and redo edits;
  `lgcp02bf31b6` Key commands for Global Commands (U.S. default preset); `lgcp2814a670` Use transport key commands;
  `lgcp59e41e86` Use the cycle area; `lgcpbfbefa96` Use input monitoring; `lgcp0c445ccf` Make tracks ready for recording;
  `lgcpb19806af` Record multiple audio takes; `lgcp317d76de` Preview take recordings; `lgcpb193382e` Create and save comps;
  `lgcpb1998a98` Flatten and merge take folders; `lgcpb1966d6a` Unpack take folders; `lgcpb19bfd0d` Punch in and out of
  audio recordings; `lgcpf7c0c964` Resize regions; `lgcpf7c0d489` Move regions; `lgcpf7c0e886` Split regions;
  `lgcpaa45acde` Join regions; `lgcpf7c0e0db` Loop regions; `lgcpf7c0ee6c` Create fades on audio regions;
  `lgcp9260fa9c` Create automatic crossfades; `lgcpe2a9f868` Bounce in place overview; `lgcp785a41c3` Bounce a project
  to an audio file; `lgcpb27f70f9` Export tracks as audio files; `lgcpc788b136` Piano Roll Editor interface;
  `lgcpfa6e7f80` Quantize timing; `lgcpce128e82` Save projects; `lgcp32e85cd9` Key commands overview.
  Note di versione: `https://support.apple.com/en-us/109503`; sintesi secondaria Logic Pro 13 (5/11/2026):
  `https://www.production-expert.com/production-expert-1/logic-pro-13-splits-drum-stems-into-kit-pieces-and-rebuilds-the-browser`.
  Differenze tra versioni: la guida online 13.0/12.x convive con 11.x/10.x; il pannello «Create New Track» e il
  Mixer qui osservati sono della 13.0; le scorciatoie citate sono il preset U.S. di 13.0 (la guida avverte che molte
  altre scorciatoie di trasporto non hanno assegnazione predefinita e vanno assegnate a mano). Preferenze dell'autore
  non sono state usate: la sessione isolata è nuova e senza personalizzazioni.

Evidenza (cartella `catene-vocali/`): `risultati/modalita-logic/logic-pro-13/01-create-new-track.webp` (`Create New Track`),
`02-tracks-audio-1.webp` (traccia Audio 1), `03-after-C-cycle-on.webp` (Cycle giallo),
`04-after-X-mixer.webp` (Mixer), `05-P-no-selection-piano-roll-empty.webp` … `08-P-piano-roll-selected-midi-region.webp`,
`09-B-shows-browser-again.webp`. AQUILA giro 1: `risultati/modalita-logic/prima/studio-playlist.png` e
`console-playlist.png`. Nel giro 2 `--screenshot --view mixer|piano` funziona: le schermate prima/dopo sono in
`risultati/modalita-logic/giro-2/prima/` e `.../dopo/` (dettaglio sotto). FL Studio: evidenze dirette in
`risultati/modalita-logic/giro-2/fl-studio-2026/` (dettaglio sotto).

## Tabella delle differenze

Colonne: **ID**; **Area**; **Fonte** (D = manuale Apple 13.0, O = osservazione diretta in Logic 13.0, C = codice/test
AQUILA, S = schermata); **Passi**; **Atteso Logic Pro**; **Effettivo AQUILA**; **Gravità** (A = blocca il risultato
per chi arriva da Logic, B = incoerenza frequente, C = rifinitura); **Prova**; **Stato**.

| ID | Area | Fonte | Passi | Atteso Logic Pro | Effettivo AQUILA (giro 1) | FL Studio 2026.2 (manuale) | Scelta AQUILA (giro 2) | Grav. | Prova e schermate | Stato |
|---|---|---|---|---|---|---|---|---|---|---|
| UI-1 | Finestra principale | D `lgcpe9cc403a`, S | Aprire un progetto vuoto | Control bar, Tracks area, Inspector, Browser, Mixer, Editor, List editor, Note pad | Barra in alto con trasporto centrale; Playlist al centro; browser a sinistra; inspector «Regione» con due strip; tool della Playlist | Flusso a finestre: Channel Rack (F6), Playlist (F5), Piano Roll (F7), Mixer (F9); pattern e audio nella Playlist | Finestra unica Studio: arrangiamento sopra, editor sotto; il profilo di tastiera non cambia la grafica | C | `prima/studio-playlist.png`; `views/*` | Confrontato a vista; struttura diversa ma coerente. Nessuna modifica |
| UI-2 | Mixer, viste | D `lgcpe9cc43f6`, O `04-after-X-mixer.webp` | Premere X; guardare i pulsanti in alto del Mixer | Viste Single/Tracks/All e filtri Audio/Inst/Aux/Bus/Input/Output/Master/VCA/MIDI | In Studio il mixer ha il suo disegno (Clean Modern) e i suoi filtri; Single/Tracks/All non verificabili con `--screenshot` in questo giro | Mixer separato (F9) con strip, insert, send e routing; nessuna vista Single/Tracks/All documentata | F9 resta accessibile in entrambi i profili; viste Single/Tracks/All e Sends on Faders restano funzione mancante (aperto) | C | Mixer Studio non catturabile da `--screenshot` in questo giro | **Aperto**: mixer catturabile ora (`--screenshot --view mixer`); viste/filtri mancanti |
| UI-3 | Menu: voci inutilizzabili | D (menu di Logic; voci grigie), C `views/menus.rs:705` | In Studio aprire un menu con una voce non eseguibile (es. una voce che chiede una selezione) | La voce resta visibile e disabilitata (grigia) | In Studio la voce viene nascosta (`if s.studio && … !works(menu,item) { return false; }`) | — | — (fuori ambito di questo giro; vedi giro 1) | B | lettura `views/menus.rs:705`; nessuna prova automatica dedicata | **Aperto / proposta** |
| UI-4 | Skin Studio/Console | C `app.rs:18081-18136`, `os-theme/src/design.rs:30-62`, S | Aspetto ▸ Skin: scegliere Studio, chiudere e riaprire; poi Console | La skin scelta persiste; Console = aspetto standard | `Design::Lemon` (Studio) predefinito in produzione; salvato in `aquila-design.txt`; `--design` per CLI; test sempre `Citrus`; Console lascia tema/stile mixer | Il tema non cambia le scorciatoie; il manuale distingue Ctrl (Win) e Cmd (Mac) | Il profilo di tastiera è una preferenza separata da skin e progetto (Gestisci scorciatoie); Console resta classica | — | codice; due schermate | **Verificato in codice e schermate**; nessuna correzione necessaria |
| UI-5 | Focus/selezione | D `lgcpe9cc3b1d` | Selezionare regione, traccia, contenuto | L'inspector cambia con selezione e *key focus* | Studio ha inspector «Regione/Traccia» che cambia con la clip selezionata; foco fra viste non verificato in questa sede | — | — (fuori ambito di questo giro; vedi giro 1) | C | solo schermata iniziale | **Da verificare** |
| T-1 | Play/Stop | D `lgcp02bf31b6`, C | Spazio da fermo / in riproduzione | Play o Stop immediato | `Space` = Play/Stop (già così) | Space Start/Stop; Ctrl/Cmd+Space Start/Pause | Uguale nei due profili e in Console | — | `shortcuts::COMMANDS`, `app.rs:14513` | **Verificato in codice** |
| T-2 | Play semplice con conteggio | D `lgcp2814a670` («Play or Stop: press Space»; il count-in appartiene alla registrazione), C `record.rs:756-763` | In Studio Song, con Count-in acceso e senza R armato, premere Play | Play parte subito (nessun conteggio) | **Prima:** conteggio di 1/2 battute anche senza armare. **Ora:** parte subito; conteggio solo con armed o con la nuova preferenza esplicita «Count in on plain Play»; i profili col vecchio Count-in acceso restano col conteggio finché non scelgono | Ctrl/Cmd+P = toggle recording metronome precount; il count-in non è legato a Play semplice | Play semplice immediato in Studio; conteggio su registrazione; preferenza esplicita per il conteggio su Play | A | Prima rosso: `studio_plain_play_starts_at_once…` falliva; ora verde. `plain_play_count_in_follows_count_in_until_chosen` verde | **Corretto** (questo giro) |
| T-3 | K: metronomo | D `lgcp02bf31b6` (Toggle Metronome Click: K), C | Premere K | Metronomo ON/OFF | **Prima:** K non faceva nulla in Studio (Ctrl+M); **ora:** in Studio K = metronomo; Ctrl+M resta | Ctrl/Cmd+M = toggle metronome; K non è un comando globale del mixer | Profilo Logic Pro: K; profilo FL Studio: Ctrl+M (K resta al ciclo dei canali nel Piano Roll AQUILA) | A | `studio_mode_takes_logic_pro_defaults_for_metronome_count_in_and_mixer` rosso→verde | **Corretto nel profilo Logic Pro** (giro 1); nel profilo FL resta Ctrl+M |
| T-4 | Shift+K: conteggio | D `lgcp02bf31b6` (Toggle Count-in: Shift-K), C | Premere Shift+K | Conteggio ON/OFF | **Prima:** nulla in Studio (Ctrl+P); **ora:** in Studio Shift+K = conteggio; Ctrl+P resta | Ctrl/Cmd+P = toggle recording metronome precount | Profilo Logic Pro: Shift+K; profilo FL Studio: Ctrl+P in Studio (Performance mode resta nel menu Playlist) | A | stesso test, rosso→verde | **Corretto nel profilo Logic Pro** (giro 1); nel profilo FL Ctrl+P (non più Performance mode in Studio) |
| T-5 | X: Mixer | D `lgcp02bf31b6` (Show/Hide Mixer: X), O `04-after-X-mixer.webp` | Premere X | Mostra/nasconde il Mixer | **Prima:** nulla in Studio (F9); **ora:** in Studio X = Mixer; F9 resta | F9 = show/hide Mixer | Profilo Logic Pro: X; profilo FL Studio: F9; gli altri restano disponibili | A | stesso test, rosso→verde | **Corretto** (questo giro) |
| T-6 | C: ciclo | D `lgcp02bf31b6` (Toggle Cycle Mode: C), O `03-after-C-cycle-on.webp` | Premere C | Ciclo ON/OFF; area del ciclo gialla nel righello | In Studio con Playlist o Piano Roll in fuoco **C sceglie lo strumento Slice** (lettera strumento); niente scorciatoia di ciclo equivalente | C = Slice tool in Playlist e Piano Roll; con Typing keyboard to piano attivo servono i tasti strumento con Shift (manuale FL) | Profilo Logic Pro: C = ciclo, con limiti sincronizzati e seconda pressione; profilo FL Studio: C = Slice | A | lettura `playlist.rs:104-118`, `piano.rs:35-46`; `--screenshot` non copre la tastiera | **Corretto nel profilo Logic Pro** (giro 2); nel profilo FL C = Slice. Rosso→verde: `studio_c_toggles…`, `studio_fl_profile…` |
| T-7 | P/B/T: viste e strumenti | D `lgcp02bf31b6` (P = Piano Roll, B = Browser, T = Tool menu), C | Premere P, B, T in Playlist | P apre/chiude il Piano Roll; B il Browser; T apre il menu degli strumenti | P = Draw, B = Paint, T = Mute in Playlist (lettere strumento FL); niente Tool menu unico | P Draw, B Paint, C Slice, T Mute; E Select, Y Playback, Z Zoom; F5 Playlist, F6 Channel Rack, F7 Piano Roll, F9 Mixer; L Pattern/Song | Profilo Logic Pro: P Piano Roll, B Browser, T menu strumenti, strumenti su A/F/V/M; profilo FL Studio: P/B/C/T strumenti, F5–F9, L, Ctrl+M, Ctrl+P. Tooltip e menu seguono il profilo | A | `playlist.rs::from_letter`; codice | **Corretto nel profilo Logic Pro** (giro 2, tool menu T con mouse/tastiera/Esc) e profilo FL (lettere e suggerimenti classici) |
| T-8 | Ritorno all'inizio | D `lgcp02bf31b6` (Go to Beginning: Return) | Premere Return | Il cursore va all'inizio | Return/Enter è assegnato a `maximize_focused` («Maximize/restore focused editor»), non all'inizio | Enter = maximizza/minimizza la Playlist; non è Go to Beginning | Enter resta Maximize focused editor in entrambi i profili; Go to Beginning non assegnato (aperto) | B | `shortcuts.rs::COMMANDS` | **Aperto** |
| T-9 | Barra trasporto e area ciclo | D `lgcp59e41e86`, S | Disegnare l'area ciclo; guardare il righello e il pulsante Cycle | Area gialla nel righello; pulsanti locator; C attiva/disattiva | Studio ha la barra sopra il righello per disegnare/spostare il ciclo (guida §Playlist) e un pulsante dedicato in alto; verifica visiva del colore giallo non fatta | — | — (fuori ambito di questo giro; vedi giro 1) | C | guida riga 753 | **Da verificare** |
| T-10 | Punch/Autopunch | D `lgcpb19bfd0d` | Armare, scegliere Autopunch e registrare un intervallo | Quick Punch-In e Autopunch con locator; punch fuori dalla parte; non tocca prima/dopo | AQUILA ha punch per note/pattern (marker) e Replace per audio; **manca una regione Auto Punch audio esplicita con in/out visibili** (vedi `master-prompt-ledger.md` §3) | Registrazione con precount, wait for input (Ctrl+I) e metronomo; Auto Punch non verificato in questo giro | Non modificato in questo giro (aperto) | A | ledger Master Prompt; nessun test nuovo | **Aperto** |
| Tr-1 | Intestazioni traccia | D `lgcpe9cc3f60`, S | Guardare le testine | Nome, icona, M, S, R, monitoraggio | Studio: tessera colorata/icona, nome, M, S, R, volume con livello, pan | Channel Rack per gli strumenti e Playlist per tracce audio e clip; mute/solo e routing al Mixer | Traccia audio e traccia con istanze di pattern nella stessa Playlist | C | `prima/studio-playlist.png` | **Corrisponde a livello funzionale** (verificato a vista) |
| Tr-2 | Strumenti e tasti modificatori | D `lgcp9b92f74c`, `lgcp5b365bf4`, `lgcp8b7459e4` | T → scegliere Pointer/Pencil/Scissors…; Command-click con altro strumento | Due menu strumenti (sinistro/Command), Pointer predefinito; Option-trascina copia | Barra strumenti con lettere (P/B/G/D/T/E/C/Z…); tasto destro menu contestuale; Alt-trascina copia (correzioni precedenti) | P/B/C/T scelgono gli strumenti; clic destro cancella note/clip; con tastiera per note attiva i tasti strumento usano Shift | Gesti AQUILA invariati; le lettere degli strumenti dipendono dal profilo (A/F/V/M con Logic Pro, P/B/C/T con FL Studio) | B | `playlist_tools.rs`; guide §Playlist | **Parziale**: gesto di copia presente, mappatura tasti diversa (vedi T-7) |
| Tr-3 | Ridimensionare | D `lgcpf7c0c964`, C `playlist_tools.rs:291` | Portare il puntatore sul bordo basso/inferiore e trascinare | Si accorcia/allunga la regione; audio non oltre il file | In Studio il tool Select mostra il cursore di resize sui bordi (guida riga 977); in Console serve il tool di ridimensionamento | — | — (fuori ambito di questo giro; vedi giro 1) | — | codice e guida | **Presente in Studio** |
| Tr-4 | Loop/estensioni | D `lgcpf7c0e0db` | Trascinare il bordo superiore destro | Loop ripetuto della regione | AQUILA ha «Loop this clip» nel menu clip e ciclo della playlist; il gesto del bordo superiore non è verificato | — | — (fuori ambito di questo giro; vedi giro 1) | B | guida riga 753 | **Da verificare** |
| Tr-5 | Taglia/incolla/unisci | D `lgcpf7c0e886`, `lgcpaa45acde` | Split al cursore / Join | Split al playhead; Join fonde in un nuovo file/regione | AQUILA: Slice, Join/Glue, Consolidate; scorciatoie e gesti non allineati a Logic | — | — (fuori ambito di questo giro; vedi giro 1) | B | `playlist.rs`, guida | **Parziale / da verificare** |
| Tr-6 | Dissolvenze e crossfade | D `lgcpf7c0ee6c`, `lgcp9260fa9c` | Trascinare all'inizio/fine con Fade; X-Fade automatico | Fade visibili; crossfade automatiche tra regioni sovrapposte | AQUILA: fade e crossfade automatiche nelle preferenze progetto; comp: crossfade configurabile (3 ms default, off/1/3/10/30) | — | — (fuori ambito di questo giro; vedi giro 1) | C | guida; `comping.rs::set_crossfade_ms` | **Parziale** |
| Tr-7 | Annulla/Ripristina | D `lgcp1dbd67ab`, C | Cmd-Z / Shift-Cmd-Z / Option-Cmd-Z | Undo, Redo, finestra Undo History (fino a 200 passi) | Ctrl/Cmd+Z, Ctrl+Shift+Z funzionano; la cronologia è nel browser (History), non una finestra Undo History con Option-Cmd-Z | — | — (fuori ambito di questo giro; vedi giro 1) | C | guida righe 3620; `history.rs` | **Parziale** |
| Tr-8 | Copia indipendente/alias | D `lgcpf7c0cea3`, C | Copiare una regione o creare alias | Copie indipendenti o alias collegati | AQUILA: clip condivise e «Make unique» (correzioni precedenti 6d73cec1 ecc.); alias non verificati | — | — (fuori ambito di questo giro; vedi giro 1) | C | HANDOFF §84; guida | **Parziale** |
| R-1 | Ascolto in ingresso | D `lgcpbfbefa96`, C `recording_pickup.rs` | Armare una traccia audio, scegliere Input monitoring | Monitoraggio indipendente da Record Enable (I arancione) | AQUILA ha R/I sulla traccia e monitor `Off / When armed / On` nelle opzioni di registrazione; telefono e mixer usano lo stesso setting | — | — (fuori ambito di questo giro; vedi giro 1) | B | `recording_pickup` test; `remote_web` test | **Parziale / corrisponde concettualmente** |
| R-2 | Take multipli e ascolto | D `lgcpb19806af`, `lgcp317d76de` | Registrare più passaggi in ciclo; aprire la take folder e ascoltare i take | Cartella take; freccia disclosure/doppio clic/Option-F; clic sul take per ascoltarlo | AQUILA: le passate vanno in corsie «Take N» (muted) sotto il leader comp; la take nuova è selezionata e nominata nel messaggio; ascolto = tasto destro ▸ Preview (non Option-F/disclosure) | — | — (fuori ambito di questo giro; vedi giro 1) | B | test `comping::unpack_comp…`; `one_click` 18/18 | **Parziale**: manca il gesto Logic immediato |
| R-3 | Comp / Quick Swipe | D `lgcpb193382e`, C | Trascinare frasi sulle corsie; salvare i comp | Quick Swipe: sezioni scelte, comp salvabili | AQUILA: tool Comp (G) trascina l'intervallo o clicca la sezione; un Annulla per scelta; undo/redo/save/reopen preservano le sorgenti | — | — (fuori ambito di questo giro; vedi giro 1) | C | `comping::` 9/9; `playlist_comp_tool` 1/1 | **Funzionante, gesti simili** |
| R-4 | Unpack/Flatten | D `lgcpb1966d6a`, `lgcpb1998a98`, C | Take folder ▸ Unpack/Flatten | Unpack: una traccia per take/comp; Flatten: sostituisce la cartella con le scelte correnti, elimina i take inutilizzati; Flatten+Merge = un'unica regione | AQUILA: «Unpack take lanes to tracks» (un Annulla, rifiuta lock/freeze/registrazione); «Flatten comp to new track» = bounce su nuova traccia, **conserva** il comp | — | — (fuori ambito di questo giro; vedi giro 1) | C | `unpack_comp…` test; `track_render.rs` | **Parziale**: nomi/gesti e semantica di Flatten diversi |
| E-1 | Piano Roll | D `lgcpc788b136` | Doppio clic su una regione MIDI | Si apre il Piano Roll e la regione è modificabile; inspector dedicato | AQUILA ha Piano Roll separato (tasto di vista proprio) con note, velocity, quantizzazione; doppio clic e scorciatoia non allineati | Piano Roll separato (F7 o clic destro sul canale/pattern), con toolbar, tastiera, griglia, inspector/velocity lane | Piano Roll nel pannello Studio (o finestra Console); F7 in entrambi i profili, P con Logic Pro; il centraggio usa l’altezza reale della griglia (corretto) | B | `views/piano.rs`, `piano.rs` | **Parziale**: P apre e centra il Piano Roll; doppio clic e gesti Logic da verificare |
| E-2 | Quantizzazione non distruttiva | D `lgcpfa6e7f80` | Impostare Time Quantize a un valore nel Piano Roll | Quantizzazione non distruttiva in riproduzione, l'originale si recupera mettendo Off | AQUILA: quantizza le note (modifica con Annulla) e ha «Quick quantize selection»; Time Quantize non distruttivo non verificato | Ctrl+Q quantizza la selezione (quick quantize); controlli in Tools/Time markers del Piano Roll; Time Quantize non distruttivo non documentato in questo giro | Quantize di AQUILA resta distruttivo con Annulla; Time Quantize non distruttivo non verificato (aperto) | B | `shortcuts.rs`; `piano.rs` | **Da verificare** |
| E-3 | Editor elenchi | D `lgcpe9cc403a` (List editors) | Event/Tempo/Signature/Marker list | Editor numerici dedicati | AQUILA ha editor eventi/tempo? non emerso in questo giro | — | — (fuori ambito di questo giro; vedi giro 1) | C | — | **Da verificare** |
| M-1 | Mixer, canali e viste | D `lgcpe9cc43f6`, O, S | Aprire il Mixer, guardare strip aux/output/master | Strip per ogni traccia + aux + output + master; viste e filtri | AQUILA: strip canali + master + bus; layout Studio «Clean Modern»; filtri/viste non verificati | Mixer (F9): strip con insert, pan, fader, meter, mute/solo; routing con send verso bus e Master | Mixer Studio nel pannello sotto l’arrangiamento, con inspector MIX BUS, insert, EQ, fader e meter; Single/Tracks/All non presenti (aperto) | C | schermate non disponibili per mixer via CLI | **Parziale**: strip e inspector verificati a vista; viste/filtri mancanti |
| M-2 | Sends on Faders | O `04-after-X-mixer.webp` | Mixer in basso: menu Sends on Faders | Presente (Off/…), per inviare ai match di fader | Non trovato equivalente in AQUILA; da verificare | Routing di FL: icone send verso le tracce di destinazione e livello del send; non esiste il menu Sends on Faders di Logic | Sends on Faders non presente in AQUILA: funzione mancante registrata (aperto) | C | — | **Da verificare** |
| M-3 | Modalità automazione | D `lgcp02bf31b6` (Read/Off/Touch/Latch) | Cambiare modalità automazione e leggere | Read/Off/Touch/Latch visibili e operativi | AQUILA ha automazione e modalità; il Master Prompt segnalava la loro visibilità da completare | — | — (fuori ambito di questo giro; vedi giro 1) | B | `master-prompt-ledger.md` §7 | **Parziale / aperto** |
| M-4 | Solo/Mute | D `lgcp02bf31b6` | Control-S solo sulle regioni selezionate; Control-Shift-M togli mute a tutti | Scorciatoie globali | AQUILA ha M/S nelle viste; scorciatoie default differenti | Solo: Ctrl+clic o Alt/Opt+clic sul pulsante Mute (o clic destro > Solo); Mute: clic sul pulsante | M/S presenti su tracce e strip; scorciatoie default non allineate (aperto) | C | `shortcuts.rs` | **Aperto** |
| P-1 | Salvataggio | D `lgcpce128e82` | Salvare; riaprire dopo chiusura inattesa | Pacchetto o cartella progetto con asset; autosave e dialogo di recupero | AQUILA: `.lmn`/legacy, cartella dati/Backup, autosave con timer, recupero proposto all'avvio; copie prima delle operazioni rischiose mancanti | Progetti .flp e backup cloud in FL 2026 (note di versione); non provato qui | Invariato: .lmn, backup e recupero AQUILA; nessun cambio di formato | B | `backup.rs`, `prefs.rs` | **Parziale / aperto** (vedi Master Prompt §8) |
| P-2 | Bounce/export | D `lgcpe2a9f868`, `lgcp785a41c3`, `lgcpb27f70f9` | Bounce in place; esportare tracce/regioni; bounce progetto | Bounce in place (24-bit, effetti, marker), Export tracce/stem, bounce a file audio con opzioni | AQUILA: Bounce/Freeze traccia, Export/Release, stem WAV/MP3; nomi, formati di default e semantica da confrontare | Export e stem nelle versioni FL; non verificato in questo giro | Invariato in questo giro | B | `track_render.rs`, `export.rs`, `export_form.rs` | **Parziale / da verificare** |

## Prime correzioni di questo giro (con prova prima rossa e poi verde)

1. **Play semplice in Studio** (`record.rs`, `prefs.rs`): come in Logic Pro, spazio/Play da fermo parte subito in
   Studio SONG; il conteggio di 1–2 battute resta sulla registrazione (armata) e, in più, su una preferenza esplicita
   «Count in on plain Play» in Impostazioni ▸ Registrazione. Migrazione: se il nuovo tasto non c'è, il valore segue
   il vecchio «Count-in» (chi lo aveva acceso mantiene ciò che aveva), finché l'utente non sceglie. In Console
   (modalità standard) il comportamento con la preferenza assente è lo stesso di prima (nessun conteggio su Play
   semplice senza armare). Prove: `studio_plain_play_starts_at_once_unless_count_in_on_plain_play_is_chosen`
   (rossa col vecchio codice: «no count-in on plain Play when the preference is off»; verde dopo),
   `studio_song_mode_counts_in_on_plain_play_without_arming_or_metronome` aggiornata a scegliere la preferenza,
   `plain_play_count_in_follows_count_in_until_chosen`. Traduzioni: etichetta in `language_functions.rs` (FR/ES/DE/PT/IT)
   e `language_russian.tsv`; guide EN/FR; novità in `packaging/changelog.json`; HANDOFF §85.
2. **Scorciatoie Logic Pro 13.0 nella skin Studio** (`app.rs`): K = metronomo, Shift+K = conteggio, X = mostralo/nascondi
   Mixer, solo con `studio_skin()` e senza tastiera per note attiva; Ctrl+M, Ctrl+P e F9 esistenti restano. In Console
   quei tasti non fanno nulla (come prima). Prova:
   `studio_mode_takes_logic_pro_defaults_for_metronome_count_in_and_mixer` (rossa col vecchio codice: K non
   cambiava il metronomo; verde dopo; verifica anche che in Console non cambi nulla).

Nel giro 1 non sono state fatte modifiche visive: le schermate servono da evidenza dello stato osservato. Nel giro 2
è stato corretto il centraggio del Piano Roll nel pannello Studio e lo strumento `--screenshot` (sotto). La grafica
originale di AQUILA non è stata ridisegnata.

## FL Studio 2026.2 — osservazioni dirette (31/12/2026)

Sessione isolata, progetto nuovo predefinito, interfaccia inglese, finestra 1710×1009 punti. Tutte le immagini sono
in `risultati/modalita-logic/giro-2/fl-studio-2026/` (JPEG 1708×1008):

- **00-finestra-iniziale-pattern.jpg** — template appena aperto: 808 Kick/Clap/HiHat/Snare/Astromonic nel Channel
  Rack, Playlist con Pattern 1, Mixer con Master e Insert, indicatore **PAT** arancione, tempo 130 BPM.
- **01-C-tastiera-note-attiva-suona-E4.jpg** — con la tastiera per note attiva (stato iniziale) il tasto semplice
  `C` **suona la nota E4**: la barra di stato mostra «Note off: E4 / velocity: 100» e i meter del Mixer si accendono;
  nessuno strumento cambia. Anche `L` e `T` hanno suonato note (C#5, G5) in questa condizione. È la conferma diretta
  della nota del manuale: «Single key shortcuts will only work when Typing keyboard to piano (Ctrl+T) is OFF».
- **02-menu-typing-keyboard-off.jpg** — disattivata la voce *Options > Typing keyboard to piano* con l'azione
  accessibilità (Cmd+T/Ctrl+T sintetici non sono arrivati a FL); la barra di stato torna ai suggerimenti dei
  controlli.
- **03-L-song.jpg / 04-L-pattern.jpg** — `L` passa da PAT (arancione) a **SONG** (verde) e di nuovo a PAT.
- **05-P-draw-clip.jpg** — `P` seleziona Draw (matita evidenziata gialla nella toolbar Playlist) e un clic sulla
  griglia della Playlist (Track 1, battuta 2) crea un clip Pattern 1.
- **06-B-paint-clips.jpg** — `B` seleziona Paint (icona blu) e un trascinamento sulla Track 2 dipinge una serie di
  clip Pattern 1.
- **07-T-mute-clip.jpg** — `T` seleziona Mute (icona rosa) e un clic sul clip della Track 1 lo attenua/muta.
- **08-C-slice-clip.jpg** e **16-clip-intero-vs-slice-C.png** — `C` seleziona Slice (icona blu) e un trascinamento
  verticale sul clip lo divide in due.
- **09-F7-piano-roll.jpg** — `F7` apre la finestra «Piano roll - 808 Kick» con la matita attiva (P era ancora
  selezionato).
- **10-piano-roll-B.jpg, 11-piano-roll-T.jpg, 12-piano-roll-C.jpg, 13-piano-roll-P.jpg** e
  **15-piano-roll-icone-B-T-C-P.png** — nel Piano Roll `B` evidenzia Pennello (blu), `T` Mute (rosa), `C` Slice
  (blu) e `P` di nuovo la matita (giallo).
- **14-piano-roll-P-nota-disegnata.jpg** — con `P` un clic sulla griglia del Piano Roll aggiunge una nota G5, con
  velocity nel pannello Control e lo step del canale acceso nel Channel Rack.

### Tastiera FL Studio 2026.2 (manuale Image-Line, `basics_shortcuts.htm`)

Windows vs Mac: Ctrl = Cmd, Alt = Option. I tasti qui sotto sono quelli del manuale; quelli con **osservato** sono
stati provati direttamente nella sessione isolata.

| Azione | FL Studio 2026.2 | Osservazione diretta |
|---|---|---|
| Play/Stop, Play/Pausa | Space; Ctrl+Space | manuale |
| Metronomo / precount / attesa input | Ctrl+M; Ctrl+P; Ctrl+I | manuale (Ctrl+P è anche il count-in: conflitto con AQUILA) |
| Pattern/Song | L | **osservato**: PAT→SONG→PAT con tastiera per note spenta; con tastiera attiva suona una nota |
| Playlist / Channel Rack / Piano Roll / Mixer | F5 / F6 / F7 / F9 | F7 osservato (apre il Piano Roll); gli altri dal manuale |
| Plugin picker, MIDI settings, info brano, chiudi tutto | F8, F10, F11, F12 | manuale |
| Finestra massimizzata, ciclo finestre, chiudi | Enter (Playlist), Tab, Esc | manuale |
| Typing keyboard to piano | Ctrl+T | non ottenuto con input sintetico; voce di menu usata per spegnerlo |
| Strumenti Playlist e Piano Roll | P Draw, B Paint, C Slice, T Mute, E Select, Y Playback, Z Zoom (Piano Roll); `5` zoom selezione | **osservati** P/B/C/T in Playlist e nel Piano Roll; E/Y/Z dal manuale |
| Note nel Piano Roll | clic destro cancella; Ctrl+G glue; Ctrl+Q quick quantize; Ctrl+B duplicate; Ctrl+A seleziona tutto; Alt/Opt+rotella cambia velocity | manuale |
| Channel Rack / step sequencer | selettore Pattern nella toolbar; Ctrl+Enter porta il fuoco alla Playlist; step accesi dal mouse | struttura osservata (pattern selector in alto, step accesi) |
| Mixer | F9; F2 rinomina; Solo Ctrl+clic / Alt+clic sul mute (o clic destro > Solo); send con icona di routing e livello | manuale; layout Master/Insert osservato |

Fonti ufficiali: `basics_shortcuts.htm`, `playlist.htm`, `pianoroll.htm`, `channelrack.htm`, `mixer.htm`,
`basics_workflow.htm`, `basics_new.htm`; note di versione Image-Line (2026 il 7 luglio, 2026.2 il 1° dicembre).
Restano non verificati direttamente i modificatori (Ctrl/Cmd/Option/Shift) via input sintetico, il routing/send di
un progetto equivalente, la registrazione audio/MIDI e il confronto visivo completo del Mixer FL con un progetto
equivalente.

## Profili di tastiera indipendenti dalla grafica (giro 2)

Decisione AQUILA: **stessa finestra, stesso progetto, stesso aspetto Studio**; l'utente sceglie solo il profilo di
tastiera. Non è una nuova skin e non salva nulla nel progetto.

- `crates/os-app/src/shortcuts.rs`: `Profile { Logic, Fl }`, `PROFILE` (chiave `shortcut_profile`, valori
  `Logic Pro` / `FL Studio`, default `Logic Pro`), `logic_keys(studio, profile)` e `Form::profile`. Il profilo vive
  in `settings.txt`; `Form::applied()` lo legge, `Form::reset()` lo riporta a Logic Pro, `Form::apply()` lo salva
  insieme ai binding personalizzati; `App::shortcuts_closed` aggiorna `state.shortcut_profile`.
- `crates/os-app/src/app.rs`: `State::shortcut_profile` (inizializzato dalla preferenza) e `App::logic_keys()` /
  `State::logic_keys()` = skin Studio **e** profilo Logic Pro. `App::fl_keys()` per il profilo FL. Le guardie di
  `studio_logic_key`, K/Shift+K/X e delle lettere strumento usano `logic_keys()`; Console (Design::Citrus) resta
  classica.
- `crates/os-app/src/playlist.rs`, `piano.rs`, `piano_tools.rs`, `views/playlist*.rs`, `views/piano*.rs`: le lettere
  degli strumenti passano da `P/B/C/T` a `A/F/V/M` solo con `logic_keys`; `studio_tool_labels` riceve
  `State::logic_keys()`; i menu strumenti e i tooltip mostrano i tasti del profilo attivo.
- Conflitto **L / Pattern-Song**: AQUILA ha già `L` che commuta PAT/SONG (come FL) e `Shift+L` come comando
  personalizzabile; nessun cambiamento necessario. Il profilo Logic non tocca `L`.
- Conflitto **Ctrl+P**: in FL è il count-in; in AQUILA Playlist lo usava per Performance mode. Nel profilo FL Studio
  dentro lo Studio, `Ctrl+P` non viene più preso da Performance mode e arriva al toggle del count-in; la voce
  Performance mode resta nel menu Playlist (senza scorciatoia stampata in quel profilo). Nel profilo Logic e in
  Console Performance mode resta su Ctrl+P.
- Conflitto **C/P/B/T e A/F/V/M**: profilo Logic Pro (default in Studio) → C ciclo (limiti e ritorno verificati),
  P Piano Roll, B Browser, T menu strumenti della vista anteriore, strumenti su A (Pencil/Draw), F (Paint/Brush),
  V (Slice), M (Mute); profilo FL Studio → C/P/B/T restano Slice/Draw/Paint/Mute, A/F/V/M non sono comandi AQUILA.
  I tooltip e i menu (Playlist, Piano Roll, Opzioni, Cmd::Tool) seguono il profilo.
- **Primo avvio/aggiornamento**: senza `shortcut_profile` salvato, in Studio vale Logic Pro (**default 0**) e in
  Console restano le lettere classiche; chi aggiorna mantiene le mappature `command_key_*` già personalizzate.
  Scegliendo FL Studio la stessa finestra e lo stesso progetto usano le lettere FL; nessuna modifica a selezione,
  routing o formato del progetto. Console ignora il profilo (restano i comandi classici).

Prove mirate (tutte verdi dopo le correzioni; le sei prove Logic sono risultate rosse col comportamento precedente
tramite disattivazione temporanea delle guardie):
`studio_mode_takes_logic_pro_defaults_for_metronome_count_in_and_mixer`,
`studio_c_toggles_the_cycle_loop_and_keeps_its_limits`,
`studio_p_toggles_the_piano_roll_and_second_press_restores_the_previous_view`,
`studio_b_toggles_the_browser_without_losing_the_view_or_search_focus`,
`studio_t_opens_the_editor_tool_menu_keyboard_mouse_esc_and_second_press`,
`studio_tool_letters_move_to_a_f_v_m_and_console_keeps_p_b_c_t`,
`studio_logic_keys_respect_modifiers_repeat_text_fields_and_settings`,
`studio_fl_profile_keeps_fl_tools_and_classic_commands_without_changing_console` (rossa prima della correzione
Ctrl+P nel profilo FL, poi verde),
`the_keyboard_profile_box_selects_logic_or_fl_and_is_applied_with_the_shortcuts`.

## Confronto visivo AQUILA — Mixer e Piano Roll (prima/dopo)

`--screenshot --view mixer|piano` mostrava sempre la Playlist per due motivi: (1) il caricamento del progetto e il
layout di avvio riapplicavano la vista; (2) in Studio la finestra unica `dock` ricava l'editor da
`studio_editor` e `dock::settle` scartava lo `z` richiesto. Correzioni in `shell.rs`: vista riapplicata dopo l'attesa
e, se lo skin è Studio, `prefs::set_text("studio_editor", "0"/"1")` per Mixer/Piano Roll prima del primo disegno.
Correzione UI confermata: il centraggio delle note usava un'altezza presunta di 700 px (`self.piano_grid.map_or(700.,
|g| g.h)`) invece della griglia reale del pannello Studio; ora `views::piano::grid_rect(s).h` (anche dopo il primo
fotogramma negli screenshot). Prova `studio_piano_roll_centers_the_channel_notes_in_the_docked_grid`: rossa col
vecchio codice (sinistra 793, destra 1007 = posizione fuori vista), verde dopo; evidenza prima/dopo sotto.

Progetto di prova: `risultati/modalita-logic/giro-2/progetto-prova.lmn`, generato con
`write_giro2_fixture_project` da `strumenti/confronto/r1.lmn` (traccia audio esistente) più un pattern originale con
12 colpi di batteria e 8 note melodiche di durate 24–168 tick e velocity 58–120, quattro istanze su due tracce e una
mandata dal track 1 al bus 4 (0,6). Le schermate usano l'interfaccia italiana di sistema, finestra 1920×1080 logici
a scala 1 (PNG 1920×1080) e scala 1,5 (PNG 2880×1620), finestra stretta 1280×800 logici a scala 1 (PNG 1280×800)
e scala 1,5 (PNG 1920×1200); canale 1 del Piano Roll per mostrare le note melodiche. Tutte in
`risultati/modalita-logic/giro-2/prima/` e `.../dopo/`:

- `studio-mixer-{normale-1920x1080|stretta-1280x800}-s1.png` / `-s1.5.png`, e gli stessi nomi in `console-mixer-…`;
- `studio-piano-{normale-1920x1080|stretta-1280x800}-s1.png` / `-s1.5.png`, e in `console-piano-…`;
- `studio-playlist-{normale-1920x1080|stretta-1280x800}-s1.png`.

Confronto (manuale Apple 13.0 e Image-Line 2026.2, osservazioni dirette Logic/FL):

- **Mixer**: in AQUILA Studio è un pannello sotto l'arrangiamento (finestra unica) con strip verticali, inspector
  «MIX BUS» (10 slot insert, EQ, uscita), fader/pan/meter, nomi colorati; in Logic 13 è in basso con viste
  Single/Tracks/All e filtri per tipo canale; in FL la F9 apre una finestra separata con insert, send e routing. AQUILA non
  ha ancora viste Single/Tracks/All né Sends on Faders (funzioni mancanti, non controlli finti); in Studio non è
  chiaro quanto il nome del bus mostri il percorso sorgente→uscita senza aprire l'inspector (da verificare).
  `--view mixer` ora produce l'immagine; nessun difetto visivo bloccante oltre a quelli annotati.
- **Piano Roll**: in AQUILA Studio è nel pannello inferiore (P con profilo Logic o F7) e mostra toolbar, inspector
  sinistro (Velocità, Quantizza, Scala, Accordi), tastiera, righello, griglia, velocity lane, tab «Pattern 1» e
  nome/colore del canale; dopo la correzione le note sono centrate e leggibili (prima restavano fuori vista). In
  Console è una finestra separata con etichette delle note sulla tastiera; in Logic il Piano Roll è un editor
  inferiore con inspector (Time Quantize ecc.) e in FL è una finestra separata F7. Restano differenze funzionali:
  Time Quantize non distruttivo non verificato, gesti di ridimensionamento/duplicazione non verificati in AQUILA
  contro FL/Logic.
- **Playlist/Channel Rack**: AQUILA ha tracce audio e istanze di pattern nello stesso arrangiamento; le istanze
  condividono il pattern (modificare il pattern cambia tutte le istanze; «Make unique» per separate), come FL.
  Manca un'indicazione esplicita nell'interfaccia del legame istanza/pattern durante la modifica (da affrontare).
- **Limiti**: FL non è stato provato con un progetto equivalente completo (solo template nuovo e strumenti/Pattern-Song
  nella sessione isolata); niente audio reale, registrazione, routing o plugin in questa sessione. Logic non è stato
  riprovato per la regione audio con P; restano dal manuale/giro 1. Prossime differenze prioritarie: viste/filtri
  Mixer e Sends on Faders (M-1/M-2), indicazione chiara del legame istanza↔pattern, gesti Piano Roll/Playlist e
  profilo di tastiera FL anche per Ctrl+M/Ctrl+P con modificatori (verificati dal manuale, non ancora con input
  diretto), Time Quantize non distruttivo.

## Prossime differenze da affrontare (in ordine)

1. ~~**Mixer:** viste Single/Tracks/All, filtri tipo canale, Sends on Faders (UI-2/M-1/M-2).~~ **Fatto** su `lavoro/01-3` (`094f4e28`: Studio Clean Modern e Studio strips, fader ambra con `send_levels` e un solo Annulla; Console invariata).
2. ~~**Chiarezza istanza↔pattern/canale:** nel Piano Roll rendere immediato il rapporto tra canale selezionato, pattern condiviso e ripetizioni nella Playlist.~~ **Fatto** su `lavoro/01-3` (`e7f9f97d`: colore di riserva identico alla Playlist, `(×N)` nella fascia del righello quando ≥ 2 clip condividono il pattern, avviso nel tooltip sui canali non di note).
3. **Menù (UI-3):** verificato in `views/menus.rs:705` e `studio_menus_hold_only_what_works`: `!works(menu, item)` nasconde solo i segnaposto non implementati della specifica FL; le voci implementate ma momentaneamente indisponibili (`Redo`, `needs_file`, clipboard vuota) restano già visibili e grigie. **Lasciato invariato intenzionalmente.**
4. **Tool menu unico** e strumento predefinito Pointer con Command-click (Tr-2). (`C/P/B/T` e `K/Shift+K/X` in Studio sono risolti tramite il profilo tastiera Logic Pro / FL Studio, con `A/F/V/M` nel profilo Logic e `P/B/C/T` nel profilo FL; `Ctrl+Shift+P` resta Performance mode nel profilo FL.)
5. **Regione Auto Punch audio** con limiti visibili in/out, pre-roll e post-roll (T-10).
6. **Take folder:** ascolto immediato dei take (Option-F / disclosure) e gesti residui di comping (R-2/R-4).
7. **Time Quantize non distruttivo** e verifica diretta dei modificatori FL e del routing in progetto equivalente.

## Aree non verificate

- Logic Pro: audio reale, driver/interfaccia audio, MIDI hardware, biblioteca suoni, plugin, sessione completa
  dall'arrangiamento all'export. La sessione era isolata e nuova: niente sound library scaricata.
- AQUILA: mixer e Piano Roll in skin Studio con schermata riuscita; prove a 150%/200% e finestre strette/
  laptop in questo giro; Windows/Linux; tastiera italiana diversa dalla U.S.; suono e esportazioni (non toccati).
- Le voci «da verificare» della tabella non hanno prova automatica o schermata dedicata: non vanno lette come difetti
  confermati.

## Comandi per ripetere

```bash
# Logic Pro 13.0 isolata (poi rimuovere la cartella temporanea)
LH=$(mktemp -d /tmp/logic-isolata.XXXXXX)
open -na "/Applications/Logic Pro.app" --env "CFFIXED_USER_HOME=$LH" --env "HOME=$LH"

# AQUILA: schermata Studio/Console con profilo temporaneo
UD=$(mktemp -d)
OPENSTUDIO_USER_DIR="$UD" /Applications/AQUILA.app/Contents/MacOS/lemonstudio \
  "strumenti/confronto/r1.lmn" --screenshot risultati/modalita-logic/prima/studio-playlist.png \
  --view playlist --design studio --wait
rm -rf "$UD"

# Prove di questo giro
bash strumenti/giro.sh studio_plain_play_starts_at_once studio_mode_takes_logic_pro_defaults \
  plain_play_count_in_follows studio_song_mode_counts_in_on_plain
```
