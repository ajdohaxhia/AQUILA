# Modalità Logic di AQUILA e Logic Pro per Mac — confronto e correzioni

Data: 30/12/2026. Branch `lavoro/01-3`, base `b301b1f7` (+ commit di questo giro, vedi fondo).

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
- **AQUILA**: sorgenti del branch `lavoro/01-3` (base `b301b1f7`) e app installata `/Applications/AQUILA.app`
  versione 2027.1.1 usata *solo* per le schermate offscreen (`--screenshot`, profilo `OPENSTUDIO_USER_DIR` temporaneo;
  lingua italiana di sistema, layout tastiera del Mac non modificato, finestra 1920×1080 logici a scala 1,00).
  Le prove automatiche girano sul branch (compilazione `strumenti/giro.sh`).
- **Direttamente provato in Logic Pro 13.0** (non solo letto): avvio/creazione traccia dalla scheda «Create New Track»
  (traccia Audio 1 creata), `C` → pulsante Cycle acceso in giallo e barra del ciclo gialla nel righello;
  `X` → Mixer mostrato in basso con viste `Single / Tracks / All`, pulsanti di tipo canale `Audio/Inst/MIDI/…`,
  `Sends on Faders: Off`. `K` è stato premuto ma l'effetto visivo (click) non è stato isolato con certezza: quanto
  segue su K viene dal manuale.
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
`04-after-X-mixer.webp` (Mixer). AQUILA: `risultati/modalita-logic/prima/studio-playlist.png` (skin Studio, progetto
`strumenti/confronto/r1.lmn`) e `console-playlist.png` (skin Console). Con `--view mixer|piano` e `--screenshot`,
questa versione dell'app ha disegnato sempre la Playlist: non è stato possibile confrontare con metodo il mixer e il
piano roll in modalità Studio in questo giro (vedi «Non verificato»).

## Tabella delle differenze

Colonne: **ID**; **Area**; **Fonte** (D = manuale Apple 13.0, O = osservazione diretta in Logic 13.0, C = codice/test
AQUILA, S = schermata); **Passi**; **Atteso Logic Pro**; **Effettivo AQUILA**; **Gravità** (A = blocca il risultato
per chi arriva da Logic, B = incoerenza frequente, C = rifinitura); **Prova**; **Stato**.

| ID | Area | Fonte | Passi | Atteso Logic Pro | Effettivo AQUILA | Grav. | Prova | Stato |
|---|---|---|---|---|---|---|---|---|
| UI-1 | Finestra principale | D `lgcpe9cc403a`, S | Aprire un progetto vuoto | Control bar, Tracks area, Inspector, Browser, Mixer, Editor, List editor, Note pad | Barra in alto con trasporto centrale; Playlist al centro; browser a sinistra; inspector «Regione» con due strip; tool della Playlist | C | `prima/studio-playlist.png`; `views/*` | Confrontato a vista; struttura diversa ma coerente. Nessuna modifica |
| UI-2 | Mixer, viste | D `lgcpe9cc43f6`, O `04-after-X-mixer.webp` | Premere X; guardare i pulsanti in alto del Mixer | Viste Single/Tracks/All e filtri Audio/Inst/Aux/Bus/Input/Output/Master/VCA/MIDI | In Studio il mixer ha il suo disegno (Clean Modern) e i suoi filtri; Single/Tracks/All non verificabili con `--screenshot` in questo giro | C | Mixer Studio non catturabile da `--screenshot` in questo giro | **Da verificare** |
| UI-3 | Menu: voci inutilizzabili | D (menu di Logic; voci grigie), C `views/menus.rs:705` | In Studio aprire un menu con una voce non eseguibile (es. una voce che chiede una selezione) | La voce resta visibile e disabilitata (grigia) | In Studio la voce viene nascosta (`if s.studio && … !works(menu,item) { return false; }`) | B | lettura `views/menus.rs:705`; nessuna prova automatica dedicata | **Aperto / proposta** |
| UI-4 | Skin Studio/Console | C `app.rs:18081-18136`, `os-theme/src/design.rs:30-62`, S | Aspetto ▸ Skin: scegliere Studio, chiudere e riaprire; poi Console | La skin scelta persiste; Console = aspetto standard | `Design::Lemon` (Studio) predefinito in produzione; salvato in `aquila-design.txt`; `--design` per CLI; test sempre `Citrus`; Console lascia tema/stile mixer | — | codice; due schermate | **Verificato in codice e schermate**; nessuna correzione necessaria |
| UI-5 | Focus/selezione | D `lgcpe9cc3b1d` | Selezionare regione, traccia, contenuto | L'inspector cambia con selezione e *key focus* | Studio ha inspector «Regione/Traccia» che cambia con la clip selezionata; foco fra viste non verificato in questa sede | C | solo schermata iniziale | **Da verificare** |
| T-1 | Play/Stop | D `lgcp02bf31b6`, C | Spazio da fermo / in riproduzione | Play o Stop immediato | `Space` = Play/Stop (già così) | — | `shortcuts::COMMANDS`, `app.rs:14513` | **Verificato in codice** |
| T-2 | Play semplice con conteggio | D `lgcp2814a670` («Play or Stop: press Space»; il count-in appartiene alla registrazione), C `record.rs:756-763` | In Studio Song, con Count-in acceso e senza R armato, premere Play | Play parte subito (nessun conteggio) | **Prima:** conteggio di 1/2 battute anche senza armare. **Ora:** parte subito; conteggio solo con armed o con la nuova preferenza esplicita «Count in on plain Play»; i profili col vecchio Count-in acceso restano col conteggio finché non scelgono | A | Prima rosso: `studio_plain_play_starts_at_once…` falliva; ora verde. `plain_play_count_in_follows_count_in_until_chosen` verde | **Corretto** (questo giro) |
| T-3 | K: metronomo | D `lgcp02bf31b6` (Toggle Metronome Click: K), C | Premere K | Metronomo ON/OFF | **Prima:** K non faceva nulla in Studio (Ctrl+M); **ora:** in Studio K = metronomo; Ctrl+M resta | A | `studio_mode_takes_logic_pro_defaults_for_metronome_count_in_and_mixer` rosso→verde | **Corretto** (questo giro) |
| T-4 | Shift+K: conteggio | D `lgcp02bf31b6` (Toggle Count-in: Shift-K), C | Premere Shift+K | Conteggio ON/OFF | **Prima:** nulla in Studio (Ctrl+P); **ora:** in Studio Shift+K = conteggio; Ctrl+P resta | A | stesso test, rosso→verde | **Corretto** (questo giro) |
| T-5 | X: Mixer | D `lgcp02bf31b6` (Show/Hide Mixer: X), O `04-after-X-mixer.webp` | Premere X | Mostra/nasconde il Mixer | **Prima:** nulla in Studio (F9); **ora:** in Studio X = Mixer; F9 resta | A | stesso test, rosso→verde | **Corretto** (questo giro) |
| T-6 | C: ciclo | D `lgcp02bf31b6` (Toggle Cycle Mode: C), O `03-after-C-cycle-on.webp` | Premere C | Ciclo ON/OFF; area del ciclo gialla nel righello | In Studio con Playlist o Piano Roll in fuoco **C sceglie lo strumento Slice** (lettera strumento); niente scorciatoia di ciclo equivalente | A | lettura `playlist.rs:104-118`, `piano.rs:35-46`; `--screenshot` non copre la tastiera | **Aperto — prossimo** (conflitto con le lettere strumento) |
| T-7 | P/B/T: viste e strumenti | D `lgcp02bf31b6` (P = Piano Roll, B = Browser, T = Tool menu), C | Premere P, B, T in Playlist | P apre/chiude il Piano Roll; B il Browser; T apre il menu degli strumenti | P = Draw, B = Paint, T = Mute in Playlist (lettere strumento FL); niente Tool menu unico | A | `playlist.rs::from_letter`; codice | **Aperto** |
| T-8 | Ritorno all'inizio | D `lgcp02bf31b6` (Go to Beginning: Return) | Premere Return | Il cursore va all'inizio | Return/Enter è assegnato a `maximize_focused` («Maximize/restore focused editor»), non all'inizio | B | `shortcuts.rs::COMMANDS` | **Aperto** |
| T-9 | Barra trasporto e area ciclo | D `lgcp59e41e86`, S | Disegnare l'area ciclo; guardare il righello e il pulsante Cycle | Area gialla nel righello; pulsanti locator; C attiva/disattiva | Studio ha la barra sopra il righello per disegnare/spostare il ciclo (guida §Playlist) e un pulsante dedicato in alto; verifica visiva del colore giallo non fatta | C | guida riga 753 | **Da verificare** |
| T-10 | Punch/Autopunch | D `lgcpb19bfd0d` | Armare, scegliere Autopunch e registrare un intervallo | Quick Punch-In e Autopunch con locator; punch fuori dalla parte; non tocca prima/dopo | AQUILA ha punch per note/pattern (marker) e Replace per audio; **manca una regione Auto Punch audio esplicita con in/out visibili** (vedi `master-prompt-ledger.md` §3) | A | ledger Master Prompt; nessun test nuovo | **Aperto** |
| Tr-1 | Intestazioni traccia | D `lgcpe9cc3f60`, S | Guardare le testine | Nome, icona, M, S, R, monitoraggio | Studio: tessera colorata/icona, nome, M, S, R, volume con livello, pan | C | `prima/studio-playlist.png` | **Corrisponde a livello funzionale** (verificato a vista) |
| Tr-2 | Strumenti e tasti modificatori | D `lgcp9b92f74c`, `lgcp5b365bf4`, `lgcp8b7459e4` | T → scegliere Pointer/Pencil/Scissors…; Command-click con altro strumento | Due menu strumenti (sinistro/Command), Pointer predefinito; Option-trascina copia | Barra strumenti con lettere (P/B/G/D/T/E/C/Z…); tasto destro menu contestuale; Alt-trascina copia (correzioni precedenti) | B | `playlist_tools.rs`; guide §Playlist | **Parziale**: gesto di copia presente, mappatura tasti diversa (vedi T-7) |
| Tr-3 | Ridimensionare | D `lgcpf7c0c964`, C `playlist_tools.rs:291` | Portare il puntatore sul bordo basso/inferiore e trascinare | Si accorcia/allunga la regione; audio non oltre il file | In Studio il tool Select mostra il cursore di resize sui bordi (guida riga 977); in Console serve il tool di ridimensionamento | — | codice e guida | **Presente in Studio** |
| Tr-4 | Loop/estensioni | D `lgcpf7c0e0db` | Trascinare il bordo superiore destro | Loop ripetuto della regione | AQUILA ha «Loop this clip» nel menu clip e ciclo della playlist; il gesto del bordo superiore non è verificato | B | guida riga 753 | **Da verificare** |
| Tr-5 | Taglia/incolla/unisci | D `lgcpf7c0e886`, `lgcpaa45acde` | Split al cursore / Join | Split al playhead; Join fonde in un nuovo file/regione | AQUILA: Slice, Join/Glue, Consolidate; scorciatoie e gesti non allineati a Logic | B | `playlist.rs`, guida | **Parziale / da verificare** |
| Tr-6 | Dissolvenze e crossfade | D `lgcpf7c0ee6c`, `lgcp9260fa9c` | Trascinare all'inizio/fine con Fade; X-Fade automatico | Fade visibili; crossfade automatiche tra regioni sovrapposte | AQUILA: fade e crossfade automatiche nelle preferenze progetto; comp: crossfade configurabile (3 ms default, off/1/3/10/30) | C | guida; `comping.rs::set_crossfade_ms` | **Parziale** |
| Tr-7 | Annulla/Ripristina | D `lgcp1dbd67ab`, C | Cmd-Z / Shift-Cmd-Z / Option-Cmd-Z | Undo, Redo, finestra Undo History (fino a 200 passi) | Ctrl/Cmd+Z, Ctrl+Shift+Z funzionano; la cronologia è nel browser (History), non una finestra Undo History con Option-Cmd-Z | C | guida righe 3620; `history.rs` | **Parziale** |
| Tr-8 | Copia indipendente/alias | D `lgcpf7c0cea3`, C | Copiare una regione o creare alias | Copie indipendenti o alias collegati | AQUILA: clip condivise e «Make unique» (correzioni precedenti 6d73cec1 ecc.); alias non verificati | C | HANDOFF §84; guida | **Parziale** |
| R-1 | Ascolto in ingresso | D `lgcpbfbefa96`, C `recording_pickup.rs` | Armare una traccia audio, scegliere Input monitoring | Monitoraggio indipendente da Record Enable (I arancione) | AQUILA ha R/I sulla traccia e monitor `Off / When armed / On` nelle opzioni di registrazione; telefono e mixer usano lo stesso setting | B | `recording_pickup` test; `remote_web` test | **Parziale / corrisponde concettualmente** |
| R-2 | Take multipli e ascolto | D `lgcpb19806af`, `lgcp317d76de` | Registrare più passaggi in ciclo; aprire la take folder e ascoltare i take | Cartella take; freccia disclosure/doppio clic/Option-F; clic sul take per ascoltarlo | AQUILA: le passate vanno in corsie «Take N» (muted) sotto il leader comp; la take nuova è selezionata e nominata nel messaggio; ascolto = tasto destro ▸ Preview (non Option-F/disclosure) | B | test `comping::unpack_comp…`; `one_click` 18/18 | **Parziale**: manca il gesto Logic immediato |
| R-3 | Comp / Quick Swipe | D `lgcpb193382e`, C | Trascinare frasi sulle corsie; salvare i comp | Quick Swipe: sezioni scelte, comp salvabili | AQUILA: tool Comp (G) trascina l'intervallo o clicca la sezione; un Annulla per scelta; undo/redo/save/reopen preservano le sorgenti | C | `comping::` 9/9; `playlist_comp_tool` 1/1 | **Funzionante, gesti simili** |
| R-4 | Unpack/Flatten | D `lgcpb1966d6a`, `lgcpb1998a98`, C | Take folder ▸ Unpack/Flatten | Unpack: una traccia per take/comp; Flatten: sostituisce la cartella con le scelte correnti, elimina i take inutilizzati; Flatten+Merge = un'unica regione | AQUILA: «Unpack take lanes to tracks» (un Annulla, rifiuta lock/freeze/registrazione); «Flatten comp to new track» = bounce su nuova traccia, **conserva** il comp | C | `unpack_comp…` test; `track_render.rs` | **Parziale**: nomi/gesti e semantica di Flatten diversi |
| E-1 | Piano Roll | D `lgcpc788b136` | Doppio clic su una regione MIDI | Si apre il Piano Roll e la regione è modificabile; inspector dedicato | AQUILA ha Piano Roll separato (tasto di vista proprio) con note, velocity, quantizzazione; doppio clic e scorciatoia non allineati | B | `views/piano.rs`, `piano.rs` | **Da verificare** |
| E-2 | Quantizzazione non distruttiva | D `lgcpfa6e7f80` | Impostare Time Quantize a un valore nel Piano Roll | Quantizzazione non distruttiva in riproduzione, l'originale si recupera mettendo Off | AQUILA: quantizza le note (modifica con Annulla) e ha «Quick quantize selection»; Time Quantize non distruttivo non verificato | B | `shortcuts.rs`; `piano.rs` | **Da verificare** |
| E-3 | Editor elenchi | D `lgcpe9cc403a` (List editors) | Event/Tempo/Signature/Marker list | Editor numerici dedicati | AQUILA ha editor eventi/tempo? non emerso in questo giro | C | — | **Da verificare** |
| M-1 | Mixer, canali e viste | D `lgcpe9cc43f6`, O, S | Aprire il Mixer, guardare strip aux/output/master | Strip per ogni traccia + aux + output + master; viste e filtri | AQUILA: strip canali + master + bus; layout Studio «Clean Modern»; filtri/viste non verificati | C | schermate non disponibili per mixer via CLI | **Da verificare** |
| M-2 | Sends on Faders | O `04-after-X-mixer.webp` | Mixer in basso: menu Sends on Faders | Presente (Off/…), per inviare ai match di fader | Non trovato equivalente in AQUILA; da verificare | C | — | **Da verificare** |
| M-3 | Modalità automazione | D `lgcp02bf31b6` (Read/Off/Touch/Latch) | Cambiare modalità automazione e leggere | Read/Off/Touch/Latch visibili e operativi | AQUILA ha automazione e modalità; il Master Prompt segnalava la loro visibilità da completare | B | `master-prompt-ledger.md` §7 | **Parziale / aperto** |
| M-4 | Solo/Mute | D `lgcp02bf31b6` | Control-S solo sulle regioni selezionate; Control-Shift-M togli mute a tutti | Scorciatoie globali | AQUILA ha M/S nelle viste; scorciatoie default differenti | C | `shortcuts.rs` | **Aperto** |
| P-1 | Salvataggio | D `lgcpce128e82` | Salvare; riaprire dopo chiusura inattesa | Pacchetto o cartella progetto con asset; autosave e dialogo di recupero | AQUILA: `.lmn`/legacy, cartella dati/Backup, autosave con timer, recupero proposto all'avvio; copie prima delle operazioni rischiose mancanti | B | `backup.rs`, `prefs.rs` | **Parziale / aperto** (vedi Master Prompt §8) |
| P-2 | Bounce/export | D `lgcpe2a9f868`, `lgcp785a41c3`, `lgcpb27f70f9` | Bounce in place; esportare tracce/regioni; bounce progetto | Bounce in place (24-bit, effetti, marker), Export tracce/stem, bounce a file audio con opzioni | AQUILA: Bounce/Freeze traccia, Export/Release, stem WAV/MP3; nomi, formati di default e semantica da confrontare | B | `track_render.rs`, `export.rs`, `export_form.rs` | **Parziale / da verificare** |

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

Non sono state fatte modifiche visive: le schermate servono da evidenza dello stato osservato e non servono quindi
«dopo». La grafica originale di AQUILA non è stata toccata.

## Prossime differenze da affrontare (in ordine)

1. **C, P, B, T nella skin Studio** (T-6/T-7): decidere come riconciliare le scorciatoie di vista/ciclo di Logic
   (`C` ciclo, `P` Piano Roll, `B` Browser, `T` menu strumenti) con le lettere strumento di AQUILA; proposta:
   in Studio mappare le lettere strumento dietro `Shift` o dal menu strumenti e dare C/P/B/T a Logic.
2. **Menù:** ingrigire in Studio le voci non disponibili invece di nasconderle (UI-3).
3. **Tool menu unico** e strumento predefinito Pointer con Command-click (Tr-2).
4. **Regione Auto Punch audio** con limiti visibili in/out, pre-roll e post-roll (T-10).
5. **Take folder:** ascolto immediato dei take (Option-F / disclosure) e nomi/gesti di Unpack/Flatten (R-2/R-4).
6. **Mixer:** viste Single/Tracks/All, filtri tipo canale, Sends on Faders (UI-2/M-1/M-2) — verificare prima con
   schermate catturabili (la CLI `--screenshot --view mixer|piano` con progetto non ha cambiato vista in questo giro).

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
