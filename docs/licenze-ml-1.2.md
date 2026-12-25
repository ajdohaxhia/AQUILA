24 dicembre 2026: l'owner ha scelto di tenere tutti i materiali; i punti non verificati restano aperti.

# Licenze dei materiali arrivati con ML Studio 1.2

Verifica del 24 dicembre 2026 sui file aggiunti fra `1e1823b5` e `origin/ml-new`
in `crates/` e `plugins/`. I percorsi qui sotto sono relativi a `codice/`.

**Legenda.** **Sì** vuol dire che una licenza o un permesso scritto copre anche
la ridistribuzione. **Non verificato** vuol dire che manca una prova: non vuol
dire che il materiale sia vietato. Per i gruppi che contengono cose diverse,
il verdetto è indicato per ciascuna parte. Non è un parere legale.

| Cartella (file) | Cos'è | Da dove viene | Licenza | Prova (file:riga) | Si può ridistribuire? | Cosa fare |
|---|---|---|---|---|---|---|
| `crates/os-app/assets/arcade` (39 PNG) | 39 miniature dei synth SWTD Audio usate da ML Arcade. | Catalogo ufficiale SWTD Audio / swtdr34mz. `sources.json` dà per ciascuna voce nome, autore, URL, release e hash; i 39 file locali corrispondono tutti al campo `thumbnail.sha256`. | Non dichiarata per le immagini. I repository dei plug-in sono 38 MPL-2.0 più BA-55 GPL-3.0, ma il README dice di confermare separatamente i termini di sorgente, binari e asset. | `crates/os-app/assets/arcade/sources.json:2-17` e seguenti per tutte le 39 voci; `plugins/ml-arcade/README.md:3-5`; `THIRD-PARTY-NOTICES.txt:22941-22947` (solo credito). | **Non verificato.** | Chiedere per iscritto a SWTD Audio una licenza che copra le miniature, oppure sostituirle; la sola licenza del codice non basta. |
| `crates/os-app/assets/original-mixer` (17 PNG) | Ritagli del mixer Original: smalti, fader, tasti, manopole, meter, viti. | Nessuna fonte o autore dichiarati. Il codice dice soltanto «approved Original mixer artwork» e le carica. I PNG non hanno testo EXIF o tEXt. | Non dichiarata. | `crates/os-app/src/views/mixer/original_art.rs:1-20`; `original_art.rs:59-74`; nessuna voce in `THIRD-PARTY-NOTICES.txt`. | **Non verificato.** | Far scrivere dall'autore provenienza e licenza; finché manca, non distribuirle o sostituirle. |
| `plugins/ml-drums/resources/default_samples` (16 WAV) | 16 one-shot del kit «Autokit default sample kit» (808, kick, snare, tom, hi-hat). | Sintesi originali di slammer, progetto sorella dello stesso autore, per Autokit v0.5.3 di REXIST (Hornfisk), commit `76629e4c…`; nessun campione commerciale. | GPL-3.0 per i WAV; il sorgente Autokit è GPL-3.0-or-later. | `plugins/ml-drums/resources/default_samples/README.md:12-18`; `plugins/ml-drums/README.md:3`; `THIRD-PARTY-NOTICES.txt:797-803`. | **Sì**, GPL-3.0: con sorgente, licenza e attribuzione. | La voce esiste già: conservare README, licenza e sorgente; non serve aggiungere altro. |
| `crates/os-app/assets/arranger` (10) | Cinque MID single-style, `rhythm-library.zip`, tre foto JPG (`acoustic-kit`, `guitar`, `synth`) e `players.png`. | I cinque MID vengono da cinque brani del Groove MIDI Dataset v1.0.0 (Google), con percorso originale annotato. Lo ZIP contiene 1.230 performance: parti GMD v1.0 di Google e «Starter Grooves by ML Studio». Per i tre JPG non c'è fonte. `players.png` ha un manifest C2PA incorporato: creato con ChatGPT/gpt-image il 23-11-2026, `trainedAlgorithmicMedia`. | GMD: CC BY 4.0. Starter Grooves: CC0 1.0. I tre JPG: non dichiarata. Per `players.png` non c'è una licenza nel file: i Terms of Use OpenAI dicono che l'utente possiede l'Output, ma non nominano l'account che l'ha generato. | `crates/os-app/assets/arranger/Groove credits.txt:1-9`; dentro `rhythm-library.zip`, `CREDITS.txt:1-2` e `GMD-LICENSE.txt:1`; `crates/os-app/src/arranger/workspace.rs:25,1673-1685`; `players.png` chunk `caBX` a 0x25, `ChatGPT` a 0xb4b, `gpt-image` a 0xb5b, `trainedAlgorithmicMedia` a 0xba7; i tre JPG non hanno EXIF né commenti. `THIRD-PARTY-NOTICES.txt:21494-21502,21504-21540` e `21466-21491`. | **Sì** per i cinque MID e per i contenuti GMD/Starter dello ZIP, con attribuzione; **non verificato** per i tre JPG e per `players.png`. | Conservare crediti, link CC BY e il testo della licenza. Per i tre JPG trovare autore e licenza. Per `players.png` conservare manifest/ conversazione e confermare che l'account ChatGPT sia dell'owner; in mancanza, non pubblicarla con le altre immagini o rifarla. |
| `plugins/lemon-chop/src/sampler12/editor` (6) | Quattro PNG (bezel, comandi, due chassis) e due ZIP di suoni: `s950-library.zip` e `sp1200-library.zip`. | S950: librerie factory Akai S900/S950 SL5000 e PSL9000, recuperate e convertite da Rutger Verberkmoes. SP-1200: WAV, HFE e dischi delle drum kit, factory disks e factory set forniti per ML Studio. Per i quattro PNG non c'è fonte. | S950: permesso di ridistribuzione fornito per ML Studio. SP-1200: «redistribution clearance» fornita per ML Studio. Per i PNG: non dichiarata. | `s950-library.zip` → `CREDIT.txt:1-4`; `THIRD-PARTY-NOTICES.txt:22592-22598`; `THIRD-PARTY-NOTICES.txt:22585-22590`; `plugins/lemon-chop/src/sampler12/library.rs:20-31` (li incorpora); `plugins/lemon-chop/src/sampler12/editor/faceplate.rs:27-48` (incorpora i PNG); nessun EXIF/tEXt nei PNG. | **Sì** per i due ZIP, nei limiti del permesso dichiarato; **non verificato** per i quattro PNG. | Conservare il CREDIT e le note sul permesso. Ottenere autore e licenza delle texture, oppure rifarle; non aggiunte alle notice perché non verificate. |
| `crates/os-app/assets/time12` (3 ZIP) | Bundle VST3 di TIME-12 1.2.3 per Linux, macOS e Windows. | TIME-12 1.2.3 di Tilr, revisione `cb86fd61…`. Linux e macOS sono build originali v1.2.3; Windows include l'adattamento del display ML Studio 3036 tramite `3036-editor.patch`. | GPL-3.0 (il testo è in `time12/LICENSE`). | `crates/os-app/assets/time12/SOURCE.txt:1-6`; `crates/os-app/assets/time12/3036-editor.patch:1-23`; `THIRD-PARTY-NOTICES.txt:20788-20790` e rilascio seguente con il testo GPL. | **Sì**, GPL-3.0: con sorgente corrispondente, patch per Windows e licenza. | Conservare la voce. La frase esistente «Unmodified VST3 bundles» non vale per `win.zip`: ho aggiunto in fondo a `THIRD-PARTY-NOTICES.txt` una precisazione, senza modificare la voce esistente (righe 23037-23046). |
| `plugins/ml-pure-player/vendor/fluidsynth/test` (2 elencati; 4 nel diff) | Quattro MIDI di test: due nomi ASCII (`____.mid`, `_mpty.mid`) e due nomi Unicode (`ⓉⒺⓈⓉ.mid`, `èmpty.mid`). | Fixture di FluidSynth v2.6.2. Le copie ASCII non sono nel tag upstream: sono state aggiunte in ML Studio 1.2 e coincidono byte per byte con le originali Unicode (SHA-256 uguali a due a due). | LGPL-2.1-or-later per FluidSynth; il MIDI `ⓉⒺⓈⓉ.mid` porta in un evento di testo «Copyright (C) 2006-2024 Pedro López-Cabanillas». | `plugins/ml-pure-player/vendor/fluidsynth/README.md:34-36`; `plugins/ml-pure-player/vendor/fluidsynth/LICENSE:1`; `plugins/ml-pure-player/vendor/fluidsynth/test/CMakeLists.txt:850-853`; `plugins/ml-pure-player/vendor/fluidsynth/test/test_utf8_open.c:25-27`; copyright nel MIDI a offset 0x1a. | **Sì**, LGPL-2.1-or-later, con licenza e sorgente. | La voce FluidSynth 2.6.2 (`THIRD-PARTY-NOTICES.txt:20024-20027`) copre il progetto; includere quattro file di test e la licenza. |
| `plugins/ml-pure-player/arranger` (2) | `Drummer-v1.zip` (108 WAV: tre kit, tre livelli di velocità e kit elettronico) e `Guitars.sf2`. | Drummer: costruito da `build_bank.py` con Naked Drums (Wilkinson Audio, mappatura di kinwie), Virtuosity Drums (Versilian Studios e Karoryfer, Austin McMahon) e Big Rusty Drums (Karoryfer), più un kit elettronico sintetizzato per ML Arranger. Guitars: due preset di chitarra estratti da GeneralUser GS 2.0.3, con hash della sorgente fissato nello script. | Naked Drums: CC BY 4.0. Virtuosity Drums e Big Rusty Drums: CC0. Kit elettronico: originale. GeneralUser GS: licenza v2.0 di S. Christian Collins (uso e modifica nei progetti software consentiti). | `plugins/ml-pure-player/arranger/Credits.txt:1-26`; `plugins/ml-pure-player/arranger/build_bank.py:200-248`; `packaging/arranger/build-guitars.py:1-8`; `THIRD-PARTY-NOTICES.txt:21466-21491` e `20736-20786`. | **Sì**, con attribuzione a Wilkinson Audio/kinwie per Naked Drums, informativa CC0 per gli altri campioni e avviso GeneralUser per le chitarre. | Le voci esistono e gli stessi crediti sono in `Credits.txt`: conservarli. |
| `plugins/ml-space-core/src/vocoder` (1 PNG) | `face.png`, 1536×1024: faccia del pannello ML Vocoder. | Generata con ChatGPT/gpt-image il 21-12-2026 secondo il manifest C2PA incorporato (`trainedAlgorithmicMedia`). Usata da `panel.rs`. | Nessuna licenza nel file. I Terms of Use OpenAI (pagina ufficiale europea, 16-01-2026, § Content → Ownership of content) dicono che, fra utente e OpenAI, l'utente possiede l'Output; manca la prova dell'account che l'ha generata. | `plugins/ml-space-core/src/vocoder/panel.rs:69`; `face.png` chunk `caBX` a 0x25, `ChatGPT` a 0xb4b, `gpt-image` a 0xb5b, `trainedAlgorithmicMedia` a 0xba7, data `2026-12-21T…` a 0xb18. | **Non verificato** finché non è documentato che a generarlo sia stato un account dell'owner o di chi ne ha i diritti. | Conservare conversazione, account, data e termini applicabili; chiedere conferma all'owner. Solo allora aggiungere la voce alle notice; altrimenti sostituire. |
| `plugins/ml-pure-player/vendor/fluidsynth/sf2` (1 SF2) | `VintageDreamsWaves-v2.sf2`, 314.640 byte: SoundFont di prova di FluidSynth. | Vintage Dreams Waves v2.0 di Ian Wilson (1996, aggiornato 1998). Il file locale ha lo stesso SHA-256 di quello del tag FluidSynth v2.6.2: è non modificato. | Freeware con condizioni: si può usare e ridistribuire se non lo si altera, modifica, rippa o converte (salvo uso privato) e se si include il copyright; niente garanzia. L'aggiornamento del 2020 permette a FluidSynth la conversione a SF3. | `plugins/ml-pure-player/vendor/fluidsynth/sf2/COPYRIGHT.txt:1-14,24-72`; SHA-256 locale e upstream `52132b2b…4585cdd`. Nessuna voce precedente in `THIRD-PARTY-NOTICES.txt`. | **Sì**, con le due condizioni: file non modificato e testo del copyright incluso. | **Fatto:** nuova voce in `THIRD-PARTY-NOTICES.txt:22956-23035`, copiata da `COPYRIGHT.txt` (spazi finali rimossi). Lasciare l'SF2 inalterato. |
| `plugins/ml-drums/assets` (1 BIN) | `icon_64_rgba.bin`: 16.384 byte, cioè 64×64 pixel RGBA grezzi. | Nessuna fonte dichiarata: nessun riferimento in `plugins/ml-drums/src`, nel README o in un manifest. Il file non viene letto dal codice. | Non dichiarata; non ci sono metadati. | `plugins/ml-drums/assets/icon_64_rgba.bin` (16384 byte; SHA-256 `4a6fbc10…c08300`); zero occorrenze di `icon_64_rgba` nei sorgenti; PNG immagine ricavato: logo «M». | **Non verificato.** | Dire chi l'ha fatto o da dove viene e con quale licenza; se è un residuo inutilizzato, toglierlo dal pacchetto. |
| `crates/os-ui/fonts/NotoCJK` (1 OTF) | `NotoSansCJKjp-Regular.otf`, font di ripiego per i glifi CJK. | Noto Sans CJK JP Regular, non modificato, dal commit `f8d15753…` di notofonts/noto-cjk; usato solo se il font UI e i simboli non hanno il glifo. | SIL Open Font License 1.1, © 2014-2021 Adobe. | `crates/os-ui/fonts/NotoCJK/SOURCE.txt:1-9`; `crates/os-ui/fonts/NotoCJK/OFL.txt:1-80`; SHA-256 `68a3fc98…375b5` uguale alla riga 6 di SOURCE; `THIRD-PARTY-NOTICES.txt:22806-22925`. | **Sì**, OFL 1.1: con copyright e licenza, non vendere il font da solo. | La voce esiste già: conservare OFL, copyright e fonte. |
| `crates/os-app/src` (1 PNG) | `fl_aero.png`, 1672×941: sfondo incorporato del tema ML Aero. | Generata con ChatGPT/gpt-image il 20-12-2026 secondo il manifest C2PA incorporato; `wallpaper.rs:161` la incorpora con `include_bytes!`. | Nessuna licenza nel file. Vale lo stesso discorso di OpenAI Terms: l'utente possiede l'Output, ma il PNG non nomina l'account né l'autore. | `crates/os-app/src/wallpaper.rs:159-162`; `fl_aero.png` chunk `caBX` a 0x25, `ChatGPT` a 0xb4b, `gpt-image` a 0xb5b, `trainedAlgorithmicMedia` a 0xba7, data `2026-12-20T…` a 0xb18. | **Non verificato** finché manca la conferma dell'account. | Come `face.png`: conservare prova di generazione e titolarità. Non aggiungere alle notice senza conferma. |
| `crates/os-app/assets/plugin-picker` (1 PNG) | `ml-patch.png`, 480×306: anteprima del plugin ML Patch. | Non dichiarata per il file. Il codice ML Patch ha SPDX GPL-3.0-or-later e un suo test può salvare un'anteprima larga 480 px (`ML_PATCH_PICKER_PICTURE`); il PNG è largo 480. Il README parla di 17 PNG precedenti e non nomina questo. | Per il PNG non c'è una dichiarazione; il codice che potrebbe averlo generato è GPL-3.0-or-later. | `crates/os-app/src/plugin_artwork.rs:18`; `crates/os-app/src/ml_patch/tests.rs:457-486`; `crates/os-app/assets/plugin-picker/README.txt:3-5`; il PNG non ha metadati. | **Non verificato.** | Documentare il comando e il commit che l'hanno prodotto e che è GPL-3.0-or-later, poi aggiungerlo al README o rifarlo. |
| `crates/os-app/assets/analog-console` (1 PNG) | `desk-atlas.png`, 768×512: quattro ritagli fotografici di banchi da mixaggio. | Nessuna fonte, autore o licenza: il codice la chiama «atlas» 2×2 e la incorpora; il PNG non ha metadati. | Non dichiarata. | `crates/os-app/src/analog_console/advanced.rs:19-27`; il PNG non ha tEXt/eXIf; nessuna voce nelle notice. | **Non verificato.** | Trovare autore e licenza delle quattro foto, oppure sostituirle con immagini proprie. Non pubblicarle sulla base del nome della cartella. |
| `crates/os-app/assets` (1 ZIP) | `arranger-midi.zip`: 5.785 file MIDI (3.133 Drums, 1.396 Keys, 1.256 Bass) per le frasi del player. | Nessuna fonte dichiarata: dentro lo ZIP ci sono solo i MIDI, senza README o credito; gli eventi di testo dei file contengono solo il nome della frase. Non è collegato ai dataset GMD o MMA già documentati. Il codice lo incorpora con `include_bytes!`. | Non dichiarata. | `crates/os-app/src/arranger/midi.rs:8`; `midi.rs:20-38`; contenuto dello ZIP contato con `unzip -l`; nessuna voce nelle notice. | **Non verificato.** | Chiedere al publisher di ML Studio autore, provenienza e licenza; aggiungere un CREDIT nello ZIP se sono suoi. Fino ad allora non pubblicarlo. |

## Note di verifica

- **Conteggio.** Il comando dell'istruzione dà 103 righe perché Git, con
  `core.quotepath` predefinito, mette fra virgolette i due nomi non ASCII e il
  loro `grep` non vede la fine `.mid`. Con `git -c core.quotepath=false diff
  --name-only --diff-filter=A 1e1823b5 origin/ml-new -- crates plugins` i
  file corrispondenti sono **105**: ai 103 dell'elenco si aggiungono
  `plugins/ml-pure-player/vendor/fluidsynth/test/ⓉⒺⓈⓉ.mid` e
  `plugins/ml-pure-player/vendor/fluidsynth/test/èmpty.mid`. Non sono copie
  mancanti dal controllo: sono le due copie Unicode dei MIDI già nella riga
  `fluidsynth/test`; le copie ASCII sono byte per byte uguali. La somma della
  tabella resta quindi 103.
- **Arcade.** I 39 file locali combaciano con i `thumbnail.sha256` di
  `sources.json`, non con i `sha256` delle immagini originali: `sources.json`
  distingue i due campi. Il README (riga 5) parla di 38 licenze MPL 2.0 e una
  GPL 3 nei repository, ma avverte che non sono i termini delle immagini.
- **OpenAI.** Ho letto la pagina ufficiale
  <https://openai.com/policies/eu-terms-of-use/> (16 gennaio 2026), sezione
  *Content → Ownership of content*: «you (a) retain your ownership rights in
  Input and (b) own the Output. We hereby assign to you all our right, title,
  and interest, if any, in and to Output.» La stessa frase è nei Terms of Use
  generali del 1º gennaio 2026. La clausola dice «you», non AQUILA: per
  questo i tre PNG con C2PA restano **non verificati** finché non si sa da
  quale account sono stati generati. Il C2PA è un manifest incorporato, non
  una verifica crittografica della firma.
- **THIRD-PARTY-NOTICES.txt.** Ho aggiunto solo in fondo le voci mancanti e
  verificate: `Vintage Dreams Waves v2.0` (testo di
  `plugins/ml-pure-player/vendor/fluidsynth/sf2/COPYRIGHT.txt`) e una
  precisazione su TIME-12 Windows, perché la voce esistente lo chiama
  «unmodified» mentre `time12/SOURCE.txt:5-6` e `3036-editor.patch` dicono il
  contrario. Non ho cambiato nessuna riga precedente. Non ho aggiunto voci per
  i materiali senza licenza o provenienza verificata.
- **Autore dei test FluidSynth.** `ⓉⒺⓈⓉ.mid` e `èmpty.mid` esistono nel tag
  v2.6.2 di FluidSynth; `____.mid` e `_mpty.mid` danno 404 sul tag. Queste
  ultime due coincidono rispettivamente con i file Unicode originali
  (SHA-256 `1af2e214…` e `066672c9…`). La licenza del progetto FluidSynth, non
  il nome delle cartelle, è la prova usata.
- **File verificati ma già coperti.** Non ho toccato le voci esistenti per
  ML Drums/Autokit (`797-803`), FluidSynth (`20024-20027`), GeneralUser
  (`20736-20786`), l'archivio ML Arranger (`21466-21491`), SP-1200/S950
  (`22585-22598`), Noto (`22806-22925`) o Arcade (`22941-22947`).
  Le voci Arcade e ML Drums contengono crediti, non una licenza: per Arcade
  il verdetto resta non verificato; ML Drums è coperto.

## Esito in breve

- **Sì, ridistribuibili con gli obblighi indicati:** 16 WAV Autokit, cinque
  MID GMD più lo ZIP GMD/Starter Grooves, ZIP S950 e SP-1200 (nei termini del
  permesso dichiarato), tre ZIP TIME-12, MIDI di test FluidSynth, i due
  pacchetti sonori di ML Arranger, Vintage Dreams Waves, Noto Sans CJK.
- **Parzialmente sì:** `crates/os-app/assets/arranger` (solo MID e ZIP) e
  `plugins/lemon-chop/src/sampler12/editor` (solo i due ZIP).
- **Non verificato** (il 24 dicembre 2026 l'owner ha scelto di tenere questi materiali e di dichiararli in `CREDITS.md`; si tolgono se chi ne ha i diritti lo chiede)**:** le 39 miniature
  Arcade; i 17 PNG del mixer Original; i tre JPG e `players.png`
  dell'Arranger; i quattro PNG di ML 12 Bit; `face.png`; `fl_aero.png`;
  `ml-patch.png`; `desk-atlas.png`; `icon_64_rgba.bin`; `arranger-midi.zip`.
- **Aggiunte fatte in `THIRD-PARTY-NOTICES.txt`:** la voce Vintage Dreams
  Waves e la rettifica TIME-12 Windows. Le mancanze non verificate non sono
  state messe nelle notice.

## Aggiunti dopo: stem senza Python (24 dicembre 2026)

| Materiale | Da dove viene | Licenza | Prova | Distribuito con AQUILA? |
|---|---|---|---|---|
| Modelli `htdemucs_fp16weights.onnx` e `htdemucs_6s_fp16weights.onnx` | StemSplit, esportati dai pesi HTDemucs di Meta: `StemSplitio/htdemucs-onnx` e `StemSplitio/htdemucs-6s-onnx` su Hugging Face | MIT | `license: mit` nelle pagine dei due modelli, letto il 25 dicembre 2026; testo in `THIRD-PARTY-NOTICES.txt` | No: li scarica chi usa la funzione |
| `rten` 0.28 e le sue librerie | Robert Knight, crates.io | MIT o Apache-2.0 | `THIRD-PARTY-NOTICES.txt`, sezione 12 | Sì |
