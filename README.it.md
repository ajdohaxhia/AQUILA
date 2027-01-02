<p align="center">
  <img src="docs/assets/aquila/logo.png" width="128" alt="Logo di AQUILA">
</p>

<h1 align="center">AQUILA</h1>

<p align="center"><a href="README.md">English</a> · Italiano</p>

<p align="center">
  Uno studio musicale gratuito e open-source per macOS, Windows e Linux.<br>
  Scrivi, registra, mixa e fai mastering in un'unica finestra.
</p>

<p align="center">
  <a href="#download">Download</a> ·
  <a href="#novità-di-questa-versione">Novità</a> ·
  <a href="#funzioni">Funzioni</a> ·
  <a href="#strumenti-ed-effetti-inclusi">Strumenti ed effetti</a> ·
  <a href="#compilazione-dai-sorgenti">Compilazione</a> ·
  <a href="#scorciatoie-da-tastiera">Scorciatoie</a> ·
  <a href="#crediti-e-licenza">Crediti</a>
</p>

<p align="center">
  <a href="https://ko-fi.com/adelajdo"><img src="docs/assets/aquila/ko-fi-it.png" height="44" alt="Sostieni AQUILA su Ko-fi"></a>
</p>

![Un brano in AQUILA: tracce e regioni, l'ispettore con il channel strip della voce e la barra con riproduzione e tempo](docs/assets/aquila/arrangement.png)

AQUILA è una DAW scritta in Rust. Abbozzi le idee come pattern nello step sequencer e nel piano roll, le disponi con audio e automazione, registri e monti le take, poi mixi e fai mastering. Ogni strumento ed effetto è incluso.

> **Stato:** pre-release. AQUILA si può usare per lavoro reale, ma tieni dei backup e lavora su copie dei progetti importanti, soprattutto quando li sposti tra AQUILA, Lemon Studio, ML Studio e FL Studio.

## Download

Le build già pronte per ogni piattaforma sono nella [pagina delle release](https://github.com/ajdohaxhia/AQUILA/releases):

| Piattaforma | File |
| --- | --- |
| Windows 10/11, x86-64 | `AQUILA-<version>-windows-x86_64-setup.exe` per installarlo, oppure il `.zip` senza installazione |
| macOS, Apple silicon | `AQUILA-<version>-macos-arm64.zip` |
| macOS, Intel | `AQUILA-<version>-macos-x86_64.zip` |
| Linux, x86-64 | `AQUILA-<version>-linux-x86_64.tar.gz` |

Ogni release elenca `SHA256SUMS.txt` per controllare i download. Le build non sono firmate: su macOS apri AQUILA una volta, poi scegli "Apri comunque" in Impostazioni di Sistema ▸ Privacy e sicurezza; su Windows scegli "Ulteriori informazioni ▸ Esegui comunque" se SmartScreen avvisa.

Su macOS puoi anche firmare una build in locale con una firma ad hoc:

```sh
codesign --force --deep --sign - "/Applications/AQUILA.app"
```

Così puoi provare le build senza un certificato Developer ID. Non sostituisce la firma e la notarizzazione che servono per distribuire senza avvisi.

AQUILA non si aggiorna da sola. **Aiuto ▸ Aggiornamenti** apre la pagina delle release, dove vengono pubblicate le nuove versioni.

<a href="https://ko-fi.com/adelajdo"><img src="docs/assets/aquila/support-it.png" alt="Sostieni AQUILA: fai una donazione su Ko-fi"></a>

Le donazioni pagano gli strumenti con cui AQUILA viene sviluppata. Vanno allo sviluppo di AQUILA, non agli autori di ML Studio e Lemon Studio.

## Novità di questa versione

Punti salienti di **AQUILA 2027.1.1.5** (note complete in **Aiuto ▸ Registro delle modifiche** o sulla [pagina delle release](https://github.com/ajdohaxhia/AQUILA/releases/tag/aquila-v2027.1.1.5)):

- **Quattro nuovi plug-in vocali** con interfaccia moderna in stile ossidiana: **ML Vocal Rider** (level rider a latenza zero con rilassamento sul rumore di fondo), **ML Air** (shelf sulle alte, exciter armonico 4×, calore e smoothing dinamico), **ML Breath** (riduttore di respiri con look-ahead di 4 ms e modalità Listen silenziata in export) e **ML Doubler** (allargatore ADT micro-pitch a 2 o 4 voci con voce centrale ancorata).
- **Catene vocali aggiornate (57/57 + 8 nuove di punta):** aggiunte otto catene **Studio Lead** in *Vocals* (*Pop Radio Ready*, *Rap Crisp & Tight*, *R&B Velvet Silk*, *Trap Wide & Airy*, *Intimate Acoustic*, *Rock Forward Grit*, *Podcast Broadcast* e *Huge Wide Hook*), aggiornate tutte le catene vocali esistenti ai nuovi processori e, scegliendo o trascinando un'altra catena preset sullo stesso insert del Mixer, la precedente viene sostituita in un solo Annulla.
- **Automazione Trim e Mixer Studio:** la modalità **Trim** in *Registra ▸ Registrazione automazione ▸ Modalità automazione* alza o abbassa le curve esistenti senza riscriverne la forma; in modalità Studio la barra del Mixer aggiunge le viste **Single / Tracks / All**, i filtri **Audio / Inst / Bus** e **Sends on Faders** (fader ambra e menu overflow su schermi stretti), mentre Console mantiene il layout classico.
- **Flusso Studio e Piano roll:** Play parte subito senza count-in, **Profilo scorciatoie** permette di scegliere tasti *Logic Pro* o *FL Studio*, i pattern ripetuti condividono lo stesso colore tra le tracce e il Piano roll centra le note all'apertura, riprende il colore del pattern e mostra `(×N)` per le clip condivise.
- **Registrazione, Comping e Remote:** Comp continua a far sentire la take precedente di default e aggiunge crossfade configurabili (off/1/3/10/30 ms), *Unpack take lanes to tracks* e *Flatten comp to new track*; Remote collega i controlli vocali ai plug-in reali con arm, monitor, annulla-take e registra-di-nuovo effettivi.
- **Miglioramenti d'uso e stabilità:** il primo loop trascinato in un brano vuoto rileva tempo e tonalità in background in un solo Annulla; i plug-in lenti mostrano una schermata *Loading…* e il warm-up resta limitato a 2 s; le clip di automazione aggiungono *Move to its own track* e *Attach to clip track*; *New track* aggiunge *Empty track*; *Missing plugins* indica la versione minima di macOS richiesta; blocco keep-awake Linux non bloccante (PR #6).
- **78 plug-in gratuiti di altri autori** affiancano gli strumenti e gli effetti di AQUILA (sintetizzatori, pianoforti calcolati, riverberi, compressori, strumenti per chitarra), insieme a **Karaoke con autotune**, **ML Pedals**, **ML Reference** e **Dividi brano**.

<p>
  <img src="docs/assets/aquila/karaoke.png" width="49%" alt="Karaoke: le note da cantare, la voce che le raggiunge e le parole">
  <img src="docs/assets/aquila/pedals.png" width="49%" alt="ML Pedals: un amplificatore, una cassa e sette pedali">
</p>

## Funzioni

### Componi

- **Step sequencer** con swing per canale, lunghezze dei loop, gruppi, stack di canali (un pattern che suona più strumenti) e colori.
- **Piano roll** con note fantasma, scale e aiuti per l'armonia, progressioni di accordi, strum, arpeggiatore, strumenti per quantizzare, legato e chop, proprietà delle note e note slide.
- **Arranger**: un batterista, un bassista, tastiere, un synth e una chitarra che seguono gli accordi e il ritmo del tuo brano, e scrivono note che puoi modificare.
- **Editor di partitura** con importazione MusicXML.
- **MPE** per i controller espressivi: intonazione, pressione e timbro per ogni nota arrivano ai plug-in che lo supportano.
- **Suonare dalla tastiera del computer** (Ctrl+T), senza una tastiera MIDI.

<p>
  <img src="docs/assets/aquila/piano-roll.png" width="49%" alt="Il piano roll con una progressione di accordi e le sue velocity">
  <img src="docs/assets/aquila/step-sequencer.png" width="49%" alt="Lo step sequencer che suona un pattern di batteria">
</p>

### Disponi

- **Arrangiamento** per pattern, clip audio e clip di automazione, con aggancio ai bordi delle clip e ai marker, sezioni del brano, corsie delle take e cartelle di tracce.
- **Clip di automazione** con curve e LFO (più **Move to its own track** / **Attach to clip track**), modalità di registrazione automazione **Trim** accanto a Touch e Latch, e controller di picco e di formula che pilotano qualsiasi parametro dall'audio o da espressioni.
- **Effetti e stili delle clip** che appartengono a una singola clip audio invece che a tutta la traccia.
- **Modalità Performance**: lancia dal vivo le clip dell'arrangiamento da una griglia, da MIDI o dalla tastiera del computer.
- **Freeze e bounce delle tracce** per liberare CPU, con lo scongelamento a un clic di distanza.

### Registra e modifica l'audio

- **Registrazione dall'ingresso del mixer** nell'arrangiamento, con corsie delle take e **comping** (con ascolto della take precedente di default, crossfade configurabili, spacchettamento su tracce e flatten della comp) per costruire la take migliore da più passaggi.
- **Time stretching e audio warping** per adattare loop e registrazioni al tempo del progetto.
- **Editor audio Tesla** per modifiche di dettaglio: fade, guadagno, time stretch e pitch shift, e riparazione di clipping, click, rumore e riverbero.
- **Karaoke**: canta su qualsiasi brano senza il suo cantante, con le parole a tempo (`.lrc` o incollate) e la voce intonata mentre canti.
- **Strumenti vocali**: vocal tuning, allineamento vocale e **separazione degli stem** sul tuo computer, senza Python (il modello è un download di 136 o 166 MB).
- **Supporto ARA** per plug-in come Melodyne che modificano l'audio direttamente nel progetto.

### Mixa e fai mastering

![Il mixer sotto l'arrangiamento, con channel strip, mandate e misuratori](docs/assets/aquila/mixer.png)

- **Mixer** con bus, mandate, sidechain, routing delle tracce e un rapido aiuto per il sidechain. In modalità Studio la testata aggiunge le viste **Single / Tracks / All**, i filtri **Audio / Inst / Bus** e **Sends on Faders**.
- **Channel strip** su ogni insert: low cut, gate, drive, EQ, compressore e de-esser.
- **Catene di effetti**: 165 per voci (incluse 8 nuove catene Studio Lead), batteria, bassi, chitarre, strumenti, mix e master, più le tue. Scegliendo un'altra catena preset sullo stesso insert si sostituisce quella precedente in un solo Annulla. Uno slot può contenere un'intera catena in un contenitore con il proprio wet/dry.
- **Mix immersivo** con un master ADM BWF e una versione per le cuffie.
- **Mix Assistant** per il gain staging e un primo bilanciamento, e **Master Assistant** per il mastering guidato.
- **Mix Lens** trova dove due tracce, come cassa e basso, si scontrano nella stessa banda bassa nello stesso momento, ti fa sentire quella banda, confronta prima e dopo alla stessa loudness e applica uno **Spectral Duck** in sidechain con un solo Annulla.
- **Mix multi-core**: tracce e strumenti vengono renderizzati su più core, campione per campione uguali a come suonano su uno solo. Gli effetti in silenzio smettono di usare la CPU.
- **Compensazione del ritardo dei plug-in**, sandboxing dei plug-in (un plug-in che va in crash viene fermato, non lo studio) e monitoraggio CPU per ogni plug-in.
- **Plug-in di terze parti**: strumenti ed effetti VST3, VST2 e CLAP, Audio Units su macOS e VST2 a 32 bit su Windows con un helper separato, scansionati in un selettore con ricerca, anteprime e preferiti.

### Lavora come vuoi

- **Browser** con cartelle di sample, tag, preferiti, ispezione della forma d'onda, anteprima dal vivo dei sample e un download gratuito dello Starter Pack.
- **Temi e aspetti**: Studio è l'aspetto che vedi qui; gli aspetti di Console e ML Studio si scelgono nelle impostazioni, con un editor di temi, skin del mixer personalizzate e barre strumenti e menu regolabili.
- **Dieci lingue dell'interfaccia**: inglese, francese, spagnolo, tedesco, portoghese, italiano, coreano, giapponese, cinese semplificato e russo.
- **Controlli personalizzabili**: riassegna azioni di mouse e tastiera e riorganizza i menu.
- **Collaborazione dal vivo**: una persona ospita dalla sua AQUILA aperta e gli altri si uniscono in rete per modificare insieme lo stesso progetto. Non servono account né server.
- **Controllo dall'esterno (facoltativo)**: una connessione MCP locale permette a un assistente AI compatibile di usare AQUILA attraverso comandi che puoi annullare, e un piano di controllo JSON-RPC fa lo stesso per gli script. Entrambi sono spenti a ogni avvio.
- **Guida utente e changelog nell'app** sotto il menu Aiuto.

### Progetti e file

- AQUILA salva i **progetti `.lmn`**: il formato di progetto di FL Studio con le impostazioni di AQUILA salvate accanto.
- Apre progetti `.lmn`, `.lemon` di Lemon Studio, `.mls` di ML Studio e `.flp` di FL Studio (FL 10 e successivi), più i progetti zippati con i loro sample.
- Importa set di Ableton Live, sessioni di Pro Tools, AAF, LMMS, MusicXML, MIDI e loop REX.
- Esporta WAV, FLAC, MP3 e Ogg Vorbis, stem per traccia del mixer e MIDI.
- Autosave e backup delle versioni sovrascritte, modelli di progetto e una cartella dati per ogni progetto per le sue registrazioni e i render.

### Privacy

AQUILA non contatta nessuno da sola. Non ha telemetria né controllo automatico degli aggiornamenti, e non parla mai con il server di ML Studio. I download e la collaborazione dal vivo partono quando li chiedi.

## Strumenti ed effetti inclusi

Ogni installazione di AQUILA include questi, senza download aggiuntivi.

**Strumenti**

| Plug-in | Cos'è |
| --- | --- |
| ML Sampler | Riproduzione di sample con envelope, LFO, filtri, stretching e streaming da disco |
| ML Chop | Chopper di sample con cue, pad e stem |
| ML 12 Bit | Kit di batteria e slicer con il suono dello SP-1200 e dell'S950, e i loro suoni di fabbrica |
| ML Drums | Drum machine con un kit di 16 suoni |
| ML Pure Player | Lettore SoundFont sul motore FluidSynth |
| ML Analog | Polysynth analogico virtuale: due oscillatori, filtro ladder, unison, chorus |
| ML Keys | Tre piano elettrici: aste, ance e corde percosse |
| ML Organ | Ruote foniche, nove drawbar, percussione e un altoparlante rotante |
| ML Pluck | Corde pizzicate: chitarre, bassi, arpa, liuto, koto, banjo |
| ML Mallet | Barre percosse, linguette, campane, ciotole, gong e una steel pan |
| ML Drum Synth | Drum machine i cui dodici suoni vengono creati mentre suoni |
| ML Trio | Synth sottrattivo a tre oscillatori |
| ML Citrus | Synth FM a sei operatori |
| ML Plasma | Synth wavetable, adattato da Gridline Plasma |
| ML Wave | Synth basato su sample |
| ML Ambient | Synth per pad e trame |
| ML Arcade | Una casa per i 39 synth gratuiti di SWTD Audio, una volta installati |
| Smith | Synth additivo che suona anche le patch Ogun dei progetti FL |
| Lemon Slicer | Beat slicer che scrive le sue slice in un pattern |
| Lemon Drum Sampler | Drum sampler multi-pad che apre i canali FPC dei progetti FL |
| Lemon SoundFont Player | Strumento SoundFont 2 con riproduzione Classic e Modern |
| ML MIDI Out | Manda le sue note a una porta MIDI hardware o software |

**Effetti**

| Categoria | Plug-in |
| --- | --- |
| Channel strip | ML Vocals, ML Guitars, ML Drum Mix |
| EQ e filtri | ML EQ (con EQ dinamico e analizzatore), ML Air (shelf, exciter 4×, calore, smoothing), ML Filter, Lemon Filter, ML Spacer, ML Low End (ottava e armoniche per i bassi), ML Split (crossover multibanda) |
| Dinamica | ML Vocal Rider (level rider a latenza zero), ML Breath (riduttore respiri con look-ahead), ML Denoise (toglie il rumore), ML Gate (con side chain), ML Bus Comp, ML 11766 (FET), ML LA2AA (ottico), ML Press, ML Limiter, ML OTT, ML Transient Processor, ML Soft Clipper, ML De-Esser, Spectral Duck |
| Spazio | ML Reverb, ML Hall, ML Space (risposte a impulsi), ML Delay, ML Multiband Delay, ML Orbit (8D) |
| Modulazione | ML Doubler (allargatore ADT micro-pitch a 2/4 voci), ML Chorus, ML Rotor (altoparlante rotante), Lemon Flanger, Lemon Phaser, ML Vocoder, Lemon Vocoder, ML Time Shaper, ML Riser |
| Distorsione | ML Pedals (chitarra e basso), ML Tape, ML Saturator, ML Fast Distortion, ML Amp, ML Waveshaper, ML 12 Bit FX |
| Pitch | ML Vocal Tune, ML Pitch Shift, ML Frequency Shift |
| Stereo e utilità | ML Patch (effetti uniti liberamente), ML Width (largo, e uguale in mono), ML Stereo Enhancer, ML Stereo Shaper, ML Balance, ML Gain, ML Phase, Lemon Peak Controller, Lemon Formula Controller |
| Ascolto e modifica | ML Meter, ML Reference (A/B contro un brano di riferimento), Lemon Drop (vista spettro e forma d'onda), ML Tesla (editor audio), ML Video Player |
| Mastering | Master Assistant |

### Di altri autori

Quando viene compilata con `packaging/plugins/plugins.json`, AQUILA include accanto al programma anche 78 progetti plug-in CLAP e VST3 gratuiti e open-source, 76 sui Mac Intel e 71 su Linux (sintetizzatori, pianoforti, organi, riverberi, delay, compressori, equalizzatori, pedali di distorsione ed effetti spettrali e di utilità). Ognuno resta compresso fino al primo utilizzo, poi viene estratto nel tuo profilo; eventuali copie installate da te hanno la precedenza. Ogni autore, indirizzo sorgente e licenza è elencato in [CREDITS.md](CREDITS.md).

## Requisiti di sistema

- **Windows** 10 o 11, x86-64. Audio ASIO e WASAPI.
- **macOS** 12 o successivo, Apple silicon o Intel. Core Audio.
- **Linux** x86-64 con glibc 2.39 o più recente (Ubuntu 24.04, Debian 13, Fedora 40 o successivo) e ALSA, PipeWire o PulseAudio.
- Una CPU a 64 bit con più core trae vantaggio dal mix multi-core. 8 GB di RAM sono un minimo comodo per i progetti più grandi.

## Compilazione dai sorgenti

### Prerequisiti

- Rust stabile (installa con [rustup](https://rustup.rs)).
- CMake, un compilatore C/C++ e Python 3. Su macOS: gli Xcode command line tools. Su Windows: Visual Studio Build Tools.
- I pacchetti di piattaforma elencati nella [guida di compilazione di Lemon Studio](https://github.com/ItsAlphaNeon/Lemon-Studio#getting-started) (per Linux: pacchetti di sviluppo ALSA, JACK e X11).

### Compila ed esegui

Clona in una cartella il cui percorso **non contenga spazi**. La build nativa di ML Plasma richiede percorsi di sorgenti e build senza spazi.

```bash
git clone https://github.com/ajdohaxhia/AQUILA.git aquila
cd aquila
PYTHON=python3 cargo run --release -p lemonstudio
```

Su macOS, se l'Xcode selezionato si trova in una cartella con spazi nel percorso (per esempio su un disco esterno chiamato `My Drive`), indica alla build i Command Line Tools: metti il prefisso `DEVELOPER_DIR=/Library/Developer/CommandLineTools` davanti al comando.

Per installare il binario nella cartella `bin` di Cargo, esegui `cargo install --path crates/lemonstudio --locked`.

La prima build compila nativamente il motore di ML Plasma. Prima di partire, controlla se ci sono **20 GiB di spazio libero su disco** nell'unità che contiene la cartella di build. Per compilare su un'altra unità, imposta `CARGO_TARGET_DIR` su una cartella lì (di nuovo senza spazi nel percorso).

### Pacchetti

- **Bundle dell'app macOS:** `cargo run -p bundle-app` crea `AQUILA.app` con l'icona di AQUILA; aggiungi `-- --install` per copiarlo in `~/Applications`.
- **Installer Windows:** `packaging/windows/LemonStudio.nsi` (NSIS).
- **Release GitHub dopo una CI verde.** Esegui **CI** su `michael-lane` con una `release_version` per mettere in coda una release su GitHub. Il controllo della release esegue `packaging/release-when-green.sh` solo dopo che quella CI riesce e verifica che il workflow della release compili il commit testato. Lascia la versione vuota per eseguire la CI senza mettere in coda una release.
- **Motore di Master Assistant** (build di release): compila `plugins/lemon-master-assistant` con CMake e JUCE 8.0.9, impacchettalo con `python packaging/bundle-master-engine.py`, poi imposta `LEMON_MASTER_BUNDLE` sullo ZIP e `LEMON_RELEASE=1` prima di compilare `lemonstudio`.

### Icone

Il marchio dell'aquila è `crates/os-app/assets/logo/aquila-mark.png`. `python tools/logo/aquila.py` (Pillow e numpy) disegna il logo a partire da quello, poi `python tools/logo/gen.py` crea le icone `.ico` e `.png` e `tools/logo/macos-icon.sh`, su macOS, crea le `.icns`. `python tools/logo/mark_path.py` scrive il marchio come tracciato, quello che il programma disegna nelle sue finestre.

### Test

```bash
cargo test --workspace --lib --bins --tests
```

Le immagini su questa pagina sono disegnate dal programma stesso, da un brano dimostrativo:

```bash
OPENSTUDIO_USER_DIR=$(mktemp -d) AQUILA_SHOTS=shots cargo run -p os-app --example shots --features shots
```

## Scorciatoie da tastiera

Su macOS, usa ⌘ al posto di Ctrl.

| Tasti | Azione |
| --- | --- |
| Space / Ctrl+Space | Play e stop / play e pausa |
| L | Passa tra modalità pattern e modalità brano |
| R | Prepara la registrazione |
| Ctrl+H | Ferma tutti i suoni |
| Ctrl+S / Ctrl+Shift+S / Ctrl+O | Salva / Salva con nome / Apri |
| Ctrl+N | Salva una nuova versione |
| Ctrl+Z / Ctrl+Y | Annulla / ripeti |
| F5 / F6 / F7 / F9 | Playlist / Rack canali / Piano roll / Mixer |
| F8 | Selettore plugin |
| Ctrl+Shift+F | Trova ed esegui qualsiasi funzione |
| Ctrl+R / Ctrl+Shift+R / Ctrl+Shift+M | Esporta WAV / MP3 / MIDI |
| Ctrl+B | Duplica la selezione |
| Ctrl+Q / Ctrl+L / Ctrl+U | Quantizza / legato / chop (Piano roll) |
| Ctrl+L / Ctrl+Shift+L | Clip, tracce o canali selezionati su tracce libere del mixer / in fila da quella selezionata |
| Ctrl+T | Suona con la tastiera del computer |

Ogni scorciatoia si può cambiare in Opzioni ▸ Controlli. In modalità Studio puoi anche scegliere tra i profili di scorciatoie **Logic Pro** e **FL Studio** in Impostazioni ▸ Generale ▸ Input ▸ Gestisci scorciatoie.

## Struttura del repository

| Percorso | Contenuto |
| --- | --- |
| `crates/lemonstudio` | Punto di ingresso dell'applicazione e finestre native |
| `crates/os-app` | Editor, viste, menu e finestre di dialogo |
| `crates/os-session` | Comandi per progetto, riproduzione, hosting dei plug-in, salvataggio e modifica |
| `crates/os-engine` | Il motore audio: schedulazione, voci, mix, rendering multi-core, compensazione del ritardo |
| `crates/os-dsp` | Blocchi DSP: channel strip, EQ, stretching, ricampionamento |
| `crates/os-model` | Il modello di progetto condiviso da ogni parte |
| `crates/os-flp` | Lettura e scrittura dei file di progetto FLP, `.lmn` e `.lemon` |
| `crates/os-host`, `os-vst2`, `os-vst3`, `os-clap` | Hosting di plugin di terze parti |
| `crates/os-ui`, `os-theme` | Disegno, widget e temi |
| `crates/os-collab` | Collaborazione dal vivo |
| `plugins/` | Gli strumenti ed effetti inclusi |
| `tools/` | Bundling, generazione del logo e strumenti per sviluppatori |
| `docs/` | Note di progetto e guida utente |

## AQUILA, ML Studio e Lemon Studio

AQUILA mette insieme due linee di sviluppo. [Lemon Studio](https://github.com/ItsAlphaNeon/Lemon-Studio) è il progetto da cui è partita, unito fino al 10 dicembre 2026. ML Studio è l'edizione di Michael Lane, unita fino alla versione 1.2. Tutto passa un'unica suite di test prima di una release.

Dove hanno costruito la stessa cosa in modo diverso, AQUILA ne ha scelta una:

- L'aspetto è quello di AQUILA. Gli aspetti di ML Studio sono in Impostazioni ▸ Aspetto; le channel strip agganciate del mixer e la vista della forma d'onda di Lemon Studio non compaiono.
- Il browser, il trasporto audio, la registrazione e i plug-in multi-uscita sono di ML Studio.
- Il mix multi-core, i contenitori di plug-in, la modalità performance, l'event editor e il control plane di Lemon Studio sono inclusi.
- I progetti si salvano come `.lmn`. I file `.lemon` e `.mls` si aprono e mantengono il proprio formato quando li salvi nello stesso file.
- Quello che richiede il server di ML Studio, come i suoi caricamenti della community, non è in AQUILA.

## Crediti e licenza

AQUILA si basa su [ML Studio di Michael Lane](https://github.com/Dorfhaus/ML-Studio) e su [Lemon Studio di ItsAlphaNeon e contributori](https://github.com/ItsAlphaNeon/Lemon-Studio). La loro intera storia del sorgente è conservata in questo repository. ML Plasma è adattato da Gridline Plasma.

AQUILA è software libero sotto la GNU GPL v3 o successiva. La build Windows include l'ASIO SDK ed è quindi solo sotto GPL v3. I [crediti](CREDITS.md) elencano tutto quello che AQUILA usa e come chiedere una modifica. Vedi la [licenza](LICENSE) e le [note di terze parti](THIRD-PARTY-NOTICES.txt) per i termini di ogni componente incluso.

AQUILA è sviluppata con strumenti di programmazione assistita dall'AI, come gran parte di Lemon Studio, il progetto da cui è partita. Molti commit indicano lo strumento come coautore. Una versione esce solo dopo essere stata compilata e aver superato i suoi test su macOS, Windows e Linux.
