# Copyright (C) 2026 AQUILA contributors
# SPDX-License-Identifier: GPL-3.0-or-later
"""Short musician-facing descriptions for the 91 AQ plugins (English / French) and search synonyms."""

DESCRIPTIONS = {
"Better 1 or 2": (
    "Plays a track in two versions, equally loud, and asks which one is better. After a dozen answers it sounds the way you like it.",
    "Suona una traccia in due versioni, allo stesso volume, e chiede quale è meglio. Dopo una dozzina di risposte suona come piace a te.",
    "assistant ear choose compare versions ab taste learn mix easy beginner tone brightness warm punch distance dirt equalizer compressor reverb saturation",
),
"Grand Piano": (
    "A concert grand seen from inside: every string can be played, the felt makes it intimate, and the lid opens or closes the sound.",
    "Un pianoforte a coda da concerto visto da dentro: ogni corda si può suonare, il feltro lo rende intimo e il coperchio apre o chiude il suono.",
    "piano pianoforte coda concert felt martello hammer pedale pedal strings corde keys tasti"),
"Studio Drums": (
    "Three recorded drum kits, for the studio, the stage and the club, with close, overhead and room microphones, from a whisper to full force.",
    "Tre batterie registrate, per lo studio, il palco e il club, con microfoni vicini, sopra e in stanza, dal sussurro alla piena forza.",
    "drums batteria kick cassa snare rullante tom hihat charleston crash ride overhead room acoustic acustica percussioni"),
"Electric Bass": (
    "An electric bass to play on its own neck, with fingers, pick or slap, a pickup to move, a palm that mutes, and a clean or amplified sound.",
    "Un basso elettrico da suonare sul suo manico, con dita, plettro o slap, un pickup da spostare, il palmo che smorza e un suono pulito o amplificato.",
    "bass basso electric elettrico finger dita pick plettro slap di amp pickup mute slide groove"),
"Strings": (
    "Violins, violas, cellos and double basses, together or one desk at a time: long, tied, plucked, bouncing or trembling, from a chamber group to a symphony.",
    "Violini, viole, violoncelli e contrabbassi, tutti insieme o un leggio alla volta: lunghi, legati, pizzicati, saltati o tremanti, dal gruppo da camera alla sinfonica.",
    "strings archi violins violini viola violas cello violoncelli bass contrabbassi orchestra orchestral legato pizzicato spiccato tremolo"),
"Workstation": (
    "Four instruments at once, each with its family, level, place and octave: bells, keys, pads, brass, strings, choirs, basses and leads, on top of each other or split over the keyboard.",
    "Quattro strumenti insieme, ognuno con famiglia, livello, posizione e ottava: campane, tastiere, tappeti, ottoni, archi, cori, bassi e lead, sovrapposti o divisi sulla tastiera.",
    "workstation rompler layer split multi keys bell pluck pad brass strings choir lead ethnic trap hiphop pop rnb lofi cinematic"),
"Mello": (
    "A keyboard whose every key runs a tape: three tapes at once, of flute, strings, choir, brass, cello or organ, that sway, hiss and end after eight seconds.",
    "Una tastiera in cui ogni tasto fa correre un nastro: tre nastri insieme, con flauto, archi, coro, ottoni, violoncello o organo, che ondeggiano, frusciano e finiscono dopo otto secondi.",
    "mello mellotron tape nastri flute flauto strings archi choir coro brass ottoni cello organ organo wow flutter drift vintage"),
"Wavetable": (
    "Two landscapes of waves to walk through: pads, basses and leads whose timbre moves while they sound, with filters, an envelope of your choice and a slow wave to move them.",
    "Due paesaggi di onde da attraversare: tappeti, bassi e lead il cui timbro si muove mentre suonano, con filtri, un inviluppo a scelta e un'onda lenta che li muove.",
    "wavetable synth synthétiseur wavetable morph unison zdf filter lfo mseg matrix edm electronic pad lead bass"),
"Poly Analog": (
    "A synthesizer with the warmth of old circuits for chords, basses and leads: two waves, three kinds of filter, envelopes to draw by hand, and notes that drift apart a little.",
    "Un sintetizzatore con il calore dei vecchi circuiti per accordi, bassi e lead: due onde, tre tipi di filtro, inviluppi da disegnare a mano e note che si scostano appena.",
    "analog analogue poly synth ladder ota svf chorus warm pad lead bass vintage"),
"Club Synth": (
    "Five neon sounds to stack, supersaw, brass, lead, pluck and sub, with a filter, an arpeggiator and a rhythmic gate: made for the dance floor.",
    "Cinque suoni al neon da sovrapporre, supersaw, ottoni, lead, pluck e sub, con filtro, arpeggiatore e un gate ritmico: fatto per la pista da ballo.",
    "club edm pop trap house supersaw brass lead pluck arp arpeggiator dance electronic"),
"Sub Bass": (
    "Deep basses and 808s, one note at a time: draw how long the note rings and how far its pitch falls, and watch the loudspeaker move.",
    "Bassi profondi e 808, una nota alla volta: disegni quanto dura la nota e quanto cade il tono, e guardi muoversi l'altoparlante.",
    "sub bass 808 mono low end basso subgrave trap hiphop drill glide drive"),
"Lo-Fi Keys": (
    "An electric piano, a toy piano, a music box and a worn tape, with wobble, vinyl dust, coarse samples and warmth: chords for a rainy evening.",
    "Un piano elettrico, un pianoforte giocattolo, un carillon e un nastro consumato, con ondeggiamento, polvere di vinile, campioni grossolani e calore: accordi per una sera di pioggia.",
    "lofi lo-fi keys rhodes electric piano toy music box carillon vinyl wobble crush dusty chill hiphop"),
"Chord Synth": (
    "One finger, a whole chord: choose the key on the circle of fifths and the kind of chord, then strum it, spread it or let it play in rhythm.",
    "Un dito, un accordo intero: scegli la tonalità sul circolo delle quinte e il tipo di accordo, poi pennalo, aprilo o lascialo suonare a ritmo.",
    "chord chords accordi synth progression progressioni inversioni strum scale scala pop house rnb ambient"),
"Resonator": (
    "Bank of tunable comb and modal resonators that track MIDI notes and chords, with decay, damping, stereo spread and wet/dry blend.",
    "Banco di risonatori comb e modali intonabili che seguono note e accordi MIDI, con decay, damping, ampiezza stereo e blend wet/dry.",
    "resonator risonatore comb modal midi pitch tuning decay damping resonances risonanze"),
"Dynamic EQ": (
    "Eight-band dynamic equalizer with zero-latency or linear-phase operation, mid/side processing, sidechain and a real-time spectrum analyzer.",
    "Equalizzatore dinamico a otto bande con funzionamento a latenza zero o fase lineare, elaborazione mid/side, sidechain e analizzatore di spettro in tempo reale.",
    "dynamic eq equalizzatore dinamico compressor multiband sidechain m/s mid side spectrum"),
"Resonance": (
    "Adaptive spectral resonance suppressor using a dynamic FFT, with selectivity, sharpness, delta monitoring, mid/side and automatic or manual modes.",
    "Soppressore adattivo di risonanze spettrali con FFT dinamica, selettività, sharpness, monitor Delta, mid/side e modalità automatica o manuale.",
    "resonance risonanza spectral soppressore suppress fft harsh sibilance room resonance delta"),
"Multiband Comp": (
    "Four-to-six-band compressor/expander with linkable bands, solo, look-ahead, sidechain input and automatic makeup for balanced mixes.",
    "Compressore/expander multibanda a quattro-sei bande con bande linkabili, solo, look-ahead, sidechain e makeup automatico per mix equilibrati.",
    "multiband compressor multibanda compressore expander dynamics mix bus mastering"),
"Maximizer": (
    "Mastering true-peak limiter with oversampled detection, Transparent, Punch, Dynamic and Crisp modes, IRC-style release and integrated LUFS readout.",
    "Limiter di mastering true-peak con rilevamento oversampled, modalità Transparent, Punch, Dynamic e Crisp, rilascio stile IRC e lettura LUFS integrata.",
    "maximizer limiter mastering true peak lufs loudness ceiling brickwall"),
"Analog Drive": (
    "Five-model analog saturator: valve, tape, console, preamp and transformer, with drive, punish stage, tilt, cut and parallel mix.",
    "Saturatore analogico a cinque modelli: valvola, nastro, console, preamp e trasformatore, con drive, stadio punish, tilt, cut e mix parallelo.",
    "analog drive saturator saturazione valve retro tape console preamp transformer distortion warmth growl"),
"Multi Echo": (
    "Multi-style delay machine with tape, analog, digital, slap, dub and ping-pong modes, groove swing, saturation and diffusion for rich rhythmic echoes.",
    "Macchina delay multistile con modalità nastro, analogica, digitale, slap, dub e ping-pong, swing ritmico, saturazione e diffusione per echi ritmici ricchi.",
    "echo delay ritardo tape analog digital slap dub pingpong groove swing diffusion"),
"Lo-Fi Box": (
    "All-in-one texture unit combining noise and vinyl, wobble, distortion, bit crush, space, magnetic wear and global magnitude with tone curves.",
    "Unità di texture tutto-in-uno con rumore e vinile, wobble, distorsione, bit crush, spazio, usura magnetica e intensità globale con curve di tono.",
    "lofi lo-fi texture vinyl noise wobble distort crush bit space wear vintage dusty"),
"Upright": (
    "An upright piano in a real room: three strings a key that are never quite in tune with each other, hammers from felt to tacks, the strip of felt of the practice pedal, and the noises of the action.",
    "Un pianoforte verticale in una stanza: tre corde per tasto mai del tutto intonate fra loro, martelletti dal feltro alle puntine, il panno del pedale della sordina e i rumori della meccanica.",
    "upright vertical piano pianoforte parlor felt detuned room warm honky tonk tack keys verticale sordina"),
"Electric Piano": (
    "Tines, reeds and struck strings built from their own physics: move the pickup to make them bark, then send them through tremolo, phaser, chorus and an amplifier.",
    "Lamelle, ance e corde percosse costruite dalla loro fisica: sposta il pickup per farle graffiare, poi passale da tremolo, phaser, chorus e amplificatore.",
    "electric piano epiano tine reed clav tremolo phaser amp soul funk jazz neo soul pianoforte elettrico ance lamelle"),
"Toy Keys": (
    "Six small instruments with a mallet you can move: toy piano, celesta, music box, vibraphone with its motor, glockenspiel and bells.",
    "Sei strumenti piccoli con una bacchetta da spostare: toy piano, celesta, carillon, vibrafono con il motore, glockenspiel e campane.",
    "toy keys celesta music box vibraphone glockenspiel bell bells carillon giocattolo vibrafono campane mallet"),
"Acoustic Bass": (
    "A double bass, plucked or bowed, and an acoustic bass guitar, with growl, fingers on the board, slides and one-string legato.",
    "Un contrabbasso, pizzicato o con l'arco, e un basso acustico, con il ruggito della corda, le dita sulla tastiera, gli slide e il legato su una corda.",
    "acoustic bass double bass contrabbasso upright pizzicato bowed arco jazz folk basso acustico slide"),
"Acoustic Guitar": (
    "Steel, nylon and twelve strings. One key can hold a whole chord, and a hand strums or picks it in time with the song in nine rhythms.",
    "Corde d'acciaio, di nylon e dodici corde. Un tasto solo può tenere un accordo intero, e una mano lo suona a tempo con la canzone in nove ritmi.",
    "acoustic guitar chitarra acustica nylon steel twelve string fingerstyle strum arpeggio picking folk chord accordi capo"),
"Electric Guitar": (
    "An electric guitar and its amplifier, from clean to lead. One key can hold a whole chord or a power chord, and the hand plays it in time with the song, mutes it with the palm or makes it ring in harmonics.",
    "Una chitarra elettrica col suo amplificatore, dal pulito al solista. Un tasto solo può tenere un accordo intero o un power chord, e la mano lo suona a tempo, lo smorza col palmo o lo fa squillare in armonici.",
    "electric guitar chitarra elettrica clean crunch lead rock funk metal power chord single coil humbucker palm mute harmonics pinch slide amp"),
"Linear EQ": (
    "A mastering equaliser that changes the tone without moving anything in time. It delays the track a little, and the song makes up for it.",
    "Un equalizzatore da mastering che cambia il tono senza spostare niente nel tempo. Ritarda un po' la traccia, e la canzone recupera da sola.",
    "linear phase mastering eq bell tilt low cut high cut mid side kernel equalizzatore fase lineare campane taglio"),
"Tilt EQ": (
    "Leans the whole sound towards dark or bright around one point, like a seesaw. Two anchors hold the very low and the very high.",
    "Inclina tutto il suono verso lo scuro o il chiaro attorno a un punto, come un'altalena. Due ancore tengono i bassissimi e gli altissimi.",
    "tilt eq baxandall mastering tone balance bright dark sub air"),
"Tube Program EQ": (
    "An equaliser for whole mixes in the old way: it raises and cuts the same low notes at once, full and clean together, and opens the top softly.",
    "Un equalizzatore per mix interi alla maniera di una volta: alza e taglia insieme gli stessi bassi, pieni e puliti, e apre gli alti con dolcezza.",
    "program passive eq equalizzatore valvolare low boost cut high air transformer warm"),
"Console EQ": (
    "The four-band equaliser of a mixing desk. Small moves are wide and gentle, large ones narrow and firm.",
    "L'equalizzatore a quattro bande di un banco. I movimenti piccoli sono larghi e dolci, quelli grandi stretti e decisi.",
    "console eq channel eq equalizzatore canale proportional q hp lp desk"),
"Graphic 31": (
    "Thirty-one sliders, a third of an octave each, that you draw in one stroke of the mouse.",
    "Trentuno cursori, un terzo d'ottava ciascuno, che disegni con un solo gesto del mouse.",
    "graphic eq 31 band equalizzatore grafico iso octave constant q foh"),
"Formant Filter": (
    "Makes any sound say A, E, I, O, U. Move the mouth by hand, or let it talk in time with the song.",
    "Fa dire A, E, I, O, U a qualunque suono. Muovi la bocca a mano, o lasciala parlare a tempo con la canzone.",
    "formant filter vowel talk wah vocal formanti vocali parlato filtro bocca"),
"Tube Comp": (
    "A soft valve compressor for the end of a mix. The louder it gets, the firmer it holds.",
    "Un compressore valvolare morbido per la fine del mix. Più il suono è forte, più lo tiene.",
    "valve tube compressor mastering soft tube optical glue bus"),
"Diode Comp": (
    "A fast bus compressor that grips and adds an edge, for drums and guitars.",
    "Un compressore da bus veloce, che stringe e aggiunge mordente, per batterie e chitarre.",
    "diode comp compressor bus punchy 1176 fet ratio snap"),
"Expander": (
    "Makes quiet parts quieter, or loud ones louder: it cleans the space between words and gives drums their punch back.",
    "Abbassa le parti piano, o alza quelle forti: pulisce lo spazio fra le parole e ridà colpo alla batteria.",
    "expander gate downward upward dynamics hysteresis sidechain"),
"Glue VCA": (
    "The compressor that holds a mix together: gentle, firm, and with steps instead of guesses.",
    "Il compressore che tiene insieme un mix: dolce, saldo, con gli scatti al posto dei tentativi.",
    "glue vca bus compressor mix mastering parallel sidechain"),
"Clip Pro": (
    "Takes the tips off the peaks without any pumping, so that the rest can be louder.",
    "Toglie le punte ai picchi senza pompare, così il resto può stare più forte.",
    "clip clipper limiter oversampling hard soft cubic fold delta low high"),
"Envelope Shaper": (
    "More or less attack, more or less body, separately for lows, mids and highs. For drums that must hit harder or ring less.",
    "Più o meno attacco, più o meno corpo, separati per bassi, medi e alti. Per batterie che devono picchiare di più o risuonare di meno.",
    "transient attack sustain three band look ahead ceiling envelope transitori attacco corpo tre bande anticipo"),
"Loudness Rider": (
    "A hand on the fader: it keeps a voice or a mix at the loudness you choose, slowly, without squashing it.",
    "Una mano sul fader: tiene una voce o un mix al volume che scegli, piano, senza schiacciarlo.",
    "loudness rider leveling fader target lufs rms automation mix bus podcast livello fader bersaglio"),
"Multiband Sat": (
    "Warmth where you want it: four to six bands, each with its own kind of saturation, so the lows can growl while the highs stay clean.",
    "Calore dove lo vuoi: da quattro a sei bande, ognuna con la sua saturazione, così i bassi graffiano e gli alti restano puliti.",
    "multiband saturation tape valve transformer clean drive crossover sync modulation saturazione multibanda nastro valvola"),
"Preamp": (
    "Four microphone preamps in one: valve, class A, transformer and FET.",
    "Quattro preamplificatori da microfono in uno: valvola, classe A, trasformatore e FET.",
    "preamp mic line valve class a transformer fet gain pad phase"),
"Console Bus": (
    "What happens to a mix that goes through a big old desk: a little weight below, rounder peaks, and channels that touch.",
    "Quello che succede a un mix che passa da un grande banco di una volta: un po' di peso sotto, picchi più rotondi, e canali che si toccano.",
    "console bus summing analog color transformer crosstalk saturation hiss calibration mixer somma console calore trasformatori diafonia saturazione fruscio"),
"Reel Tape": (
    "A reel of studio tape: fuller lows, softer highs, rounded peaks, and a pitch that is never quite still.",
    "Una bobina di nastro da studio: bassi più pieni, alti più morbidi, picchi arrotondati, e un'intonazione mai del tutto ferma.",
    "reel tape magnetic tape saturation warm wow flutter hiss bias flux head bump mastering nastro magnetico saturazione calore sbobinatura fruscio"),
"Cassette": (
    "A cassette in a small player: darker, wobbly, with gaps and hiss if you ask for them. Nothing hisses while nothing plays.",
    "Una cassetta in un piccolo mangianastri: più scura, ondeggiante, con buchi e fruscio se li chiedi. Se non suona niente, non fruscia niente.",
    "cassette compact tape type I II IV warm lofi hiss warble azimuth dropout cassetta nastro saturazione fruscio ondeggiamento"),
"Vinyl": (
    "A record on a turntable: dust, crackles, a slow wobble and the bass in the middle. The surface is heard only while something plays.",
    "Un disco sul piatto: polvere, crepitii, un lento ondeggiare e i bassi al centro. La superficie si sente solo mentre suona qualcosa.",
    "vinyl record turntable dust crackle pop warp wow riaa mono bass rumble lofi giradischi vinile polvere crepitio fruscio ronzio"),
"Tube Warmth": (
    "Two valves that add the warmth of old recordings, from a breath to a growl.",
    "Due valvole che aggiungono il calore dei vecchi dischi, da un soffio a un ringhio.",
    "tube warmth triode valve saturator harmonics bias sag warmth analog"),
"Bitcrush Pro": (
    "Early samplers, game consoles and broken radios: fewer bits and fewer samples.",
    "Primi campionatori, console da gioco e radio rotte: meno bit e meno campioni.",
    "bitcrush bit crusher reduction lo-fi vintage 12 bit sample rate dither jitter"),
"Cabinet": (
    "The speaker box and two microphones for a guitar or a bass recorded straight into the interface. Move the microphones with the mouse.",
    "La cassa e due microfoni per una chitarra o un basso registrati direttamente nella scheda. I microfoni si spostano con il mouse.",
    "cabinet guitar bass speaker impulse response cabinet mic room microphone phase distance axis speaker cab cassa chitarra basso microfono stanza cono"),
"Sub Harm": (
    "Follows a bass and adds an octave below it, and harmonics that make it heard on a phone too.",
    "Segue un basso e aggiunge un'ottava sotto, e armoniche che lo fanno sentire anche dal telefono.",
    "sub harm octave twelfth harmonics small speaker kick 808 bass subarmoniche ottava dodicesima armoniche cassa"),
"Vintage Verb": (
    "Halls, plates and rooms with the colour of three ages, from warm and dark to open and clear.",
    "Sale, piastre e stanze con il colore di tre epoche, dal caldo e scuro all'aperto e limpido.",
    "vintage verb reverb hall plate chamber sanctuary 70s 80s modern decay predelay modulation riverbero sala piastra camera santuario"),
"Massive Space": (
    "Echoes that melt into an enormous cloud. Freeze leaves it hanging there while the song plays.",
    "Echi che si sciolgono in una nuvola enorme. Freeze la lascia sospesa mentre la canzone suona.",
    "massive space echo delay cosmic wash dense warp freeze stereo tail eco ritardo cosmico nuvola densita gelo stereo"),
"Shimmer": (
    "A reverb whose tail rises like a choir, a fifth or an octave above the sound, or sinks below it.",
    "Un riverbero la cui coda sale come un coro, una quinta o un'ottava sopra il suono, o scende sotto.",
    "shimmer reverb octave pitch shift freeze damp pad riverbero ottava trasposizione coda luccichio"),
"Plate": (
    "A sheet of steel that rings: the smooth reverb of countless voices and snares.",
    "Una lastra d'acciaio che risuona: il riverbero liscio di tante voci e tanti rullanti.",
    "plate reverb piastra dense smooth vocal snare ambient"),
"Room Verb": (
    "A real room, from a closet to a hall, that you feel more than hear.",
    "Una stanza vera, da uno sgabuzzino a una sala, che si avverte più che sentirsi.",
    "room reverb stanza chamber early late natural depth stereo"),
"Spring": (
    "The springs of a guitar amplifier: a splash on the attack and a short metal ring after it.",
    "Le molle di un amplificatore per chitarra: uno schizzo sull'attacco e un breve suono di metallo dopo.",
    "spring reverb molla tank guitar amp surf drip chirp dispersion riverbero sorgente chitarra amplificatore"),
"Reverse Reverb": (
    "A swell that grows before the word or the hit and stops when it arrives. It has to hear ahead, so it delays the track, and the song makes up for it.",
    "Un'onda che cresce prima della parola o del colpo e si ferma quando arriva. Deve sentire in anticipo: ritarda la traccia, e la canzone recupera da sola.",
    "reverse reverb swell tempo sync pre delay ducking inverso riverbero rigonfiamento attacco"),
"Crystal Echo": (
    "Echoes cut into slices and played backwards, higher or lower, until they fade.",
    "Echi tagliati a fette e suonati al contrario, più alti o più bassi, finché svaniscono.",
    "reverse echo backwards slices granular cloud tape riciclo eco rovescio fette granulare nuvola nastro"),
"Grain Delay": (
    "An echo that comes back as a cloud of tiny pieces instead of a copy.",
    "Un'eco che torna come una nuvola di pezzettini invece che come una copia.",
    "granular delay grains cloud jitter spray diffuse feedback eco granulare grani nuvola diffusione"),
"Tape Echo": (
    "An echo machine with three heads on a loop of tape, and a spring behind it.",
    "Una macchina per l'eco con tre testine su un anello di nastro, e una molla dietro.",
    "tape echo heads wow flutter spring limiter feedback nastro testine molla limitatore"),
"BBD Delay": (
    "The dark, soft echo of an analog pedal, darker every time it comes back.",
    "L'eco scura e morbida di un pedale analogico, più scura ogni volta che torna.",
    "bbd bucket brigade analog dark compander clock ping pong secchielli analogico companding rumore"),
"Formant Shifter": (
    "Moves the pitch of a voice and the size of who sings, each on its own: deeper, younger, or a robot.",
    "Sposta l'intonazione di una voce e la grandezza di chi canta, ognuna per conto suo: più profonda, più giovane, o un robot.",
    "formant shifter pitch vocal voice robot harmony transpose formanti intonazione voce trasposizione"),
"Micro Width": (
    "Opens a mono sound to the sides and leaves its middle where it was: in mono nothing goes missing.",
    "Apre ai lati un suono mono e lascia il centro dov'era: in mono non manca niente.",
    "micro width widener stereo detune chorus slap focus mono allargatore stereo ampiezza centro"),
"Sweep Filter": (
    "A filter that opens and closes in time with the song, or with how hard you play.",
    "Un filtro che si apre e si chiude a tempo con la canzone, o con la forza di quello che suoni.",
    "sweep filter resonant wah envelope follower lfo steps filter drive analog filtro risonante spazzata inviluppo passo"),
"Auto Pan": (
    "Moves a sound from side to side, at its own speed or with the song, along a curve that you draw.",
    "Porta un suono da un lato all'altro, per conto suo o a tempo con la canzone, lungo una curva che disegni tu.",
    "auto pan autopan pan stereo rhythmic groove swing lfo"),
"Ring Mod": (
    "Turns a sound into bells, metal or a buzz by multiplying it with another one.",
    "Trasforma un suono in campane, metallo o ronzio moltiplicandolo per un altro.",
    "ring mod ring modulation carrier sidechain midi pitch follow waveform morph stereo bell metallic anello modulazione portante campana metallico"),
"Vibrato": (
    "Pitch that goes up and down and nothing else: tape, strings or a worried radio.",
    "Solo l'intonazione che va su e giù: un nastro, degli archi o una radio inquieta.",
    "vibrato pitch modulation sync drift stereo quadrature"),
"Tremolo": (
    "Optical, valve, sine, triangle and hard-chop tremolo with tempo sync and quadrature stereo.",
    "Trémolo optique, à lampes, sinusoïdal, triangulaire et découpe franche, avec synchronisation au tempo et stéréo en quadrature.",
    "tremolo optical valve chop amplitude modulation sync quadrature stereo trémolo"),
"Harmonizer": (
    "Sings along with you: up to four voices that stay in the key of the song.",
    "Canta insieme a te: fino a quattro voci che restano nella tonalità della canzone.",
    "harmonizer harmonizer harmony vocal diatonic key scale voices coro armonia voci diatonico tonalita"),
"Stutter": (
    "Repeats, reverses, chops or stops a slice of the sound, always in time.",
    "Ripete, rovescia, spezzetta o ferma una fetta di suono, sempre a tempo.",
    "stutter beat repeat glitch reverse gate tape stop slice ritmo ripetizione rovescio fetta"),
"Filter Bank": (
    "Eight narrow filters that light up together or one after the other, like a melody made of tone.",
    "Otto filtri stretti che si accendono insieme o uno dopo l'altro, come una melodia fatta di timbro.",
    "filter bank resonant bands sequence steps pan formant comb parallel serial banco filtri risonanti bande sequenza passi"),
"MidSide": (
    "Brightens or darkens the middle and the sides of a mix separately, and makes it wider or narrower.",
    "Schiarisce o scurisce separatamente il centro e i lati di un mix, e lo fa più largo o più stretto.",
    "mid side m/s matrix tilt eq stereo width bass mono crossover balance centro lati matrice inclinazione larghezza"),
"Phase Align": (
    "Two microphones on the same thing, one on the left and one on the right: it lines them up so that they add instead of cancelling.",
    "Due microfoni sulla stessa cosa, uno a sinistra e uno a destra: li mette in fila, così si sommano invece di annullarsi.",
    "phase align alignment polarity delay allpass correlation mic drums fase allineamento polarita ritardo correlazione microfoni"),
"Sidechain Duck": (
    "Makes a sound step aside on every beat, with a curve you draw. No kick to connect, unless you want one.",
    "Fa spostare un suono a ogni battito, con una curva che disegni tu. Senza collegare nessuna cassa, se non vuoi.",
    "sidechain duck ducking pump kick sync midi curve crossover bassi medi alti pompa"),
"Loudness Meter": (
    "Tells you how loud your song is, with the numbers that streaming services and radio stations look at. It changes nothing.",
    "Ti dice quanto è forte la tua canzone, con i numeri che guardano i servizi di streaming e le radio. Non cambia niente.",
    "loudness meter lufs true peak lra plr ebu r128 bs1770 momentary short term integrated misuratore picco"),
"Spectrum Lab": (
    "Shows what a sound is made of while it plays: the notes, the highs, how wide it is. It changes nothing.",
    "Mostra di che cosa è fatto un suono mentre suona: le note, gli alti, quanto è largo. Non cambia niente.",
    "spectrum analyzer fft cqt peak hold tilt waterfall cascade goniometer correlation spettro analizzatore picco cascata goniometro"),
"HalfTime": (
    "Plays one track at half speed or slower while the song goes on, in loops of one beat to eight bars that catch up with the song, with reverse, swell, and lows and highs that stay in time.",
    "Fa andare una traccia a metà velocità o più piano mentre la canzone continua, a giri da un battito a otto battute che si riallineano da soli, con reverse, crescendo, e bassi e alti che restano a tempo.",
    "halftime half time slow mezzo tempo metà velocità lento rallenta trap drag reverse swell demi vitesse ralenti"),
"Beat Shaper": (
    "Draw how time and volume move through one to four bars: stutters, scratches, tape stops, gates and ducking, locked to the song, in thirty-six slots that MIDI notes can play.",
    "Disegna come si muovono il tempo e il volume in una o quattro battute: stutter, scratch, tape stop, gate e ducking agganciati alla canzone, in trentasei posti che si suonano con le note MIDI.",
    "beat shaper time volume envelope draw stutter scratch tape stop gate glitch trance duck sidechain disegna tempo volume inviluppo"),
    "Orchestral Perc": ("Timpani, bass drum, snare, cymbals, gong and small metals under the lower keys, and under the upper ones a glockenspiel, xylophone, marimba, vibraphone, tubular bells or balafon, all recorded.", "Timpani, grancassa, rullante, piatti, gong e piccoli metalli sotto i tasti bassi, e sotto quelli alti un glockenspiel, uno xilofono, una marimba, un vibrafono, le campane tubolari o un balafon, tutti registrati.", "orchestral percussion timpani bass drum snare cymbals gong triangle glockenspiel xylophone marimba vibraphone tubular bells balafon mallets film trailer percussioni orchestra campane tubolari xilofono vibrafono percussions d'orchestre timbales cloches"),
    "Percussion": ("Congas, bongos, a cajon, darbukas, frame drums, tambourine, wood, bells and shakers on one table, every stroke recorded: for grooves beside or instead of a drum kit.", "Congas, bongos, cajon, darbuka, tamburi a cornice, tamburello, legni, campanacci e shaker su un solo tavolo, ogni colpo registrato: per ritmi accanto alla batteria o al suo posto.", "percussion hand drums conga bongo cajon darbuka frame drum tambourine shaker cabasa guiro claves woodblock cowbell agogo triangle claps percussioni a mano tamburello legni campanacci percussions tambourin cloches groove latin afro"),
    "Brass": ("Four real brass instruments (trumpet, trombone, French horn and tuba), recorded note by note and playable alone or as a section of up to four, for fanfares, funk hits and film swells.", "Quattro ottoni veri, tromba, trombone, corno francese e tuba, registrati nota per nota e suonabili da soli o in sezione fino a quattro, per fanfare, colpi funk e crescendo da film.", "ottoni tromba trombone corno tuba fiati fanfara sezione brass trumpet french horn ensemble section fanfare cuivres trompette cor harmonie funk stabs muted film swell scoop sordina sourdine crescendo souffle vibrato"),
    "Reed": ("Five real reeds (tenor sax, saxello, clarinet, oboe and bassoon), recorded note by note with breath, scoop and growl, for jazz, klezmer and smoky film tunes.", "Cinque legni veri, sassofono tenore, saxello, clarinetto, oboe e fagotto, registrati nota per nota con fiato, scivolo d'attacco e ringhio, per jazz, klezmer e temi da film fumosi.", "ance clarinetto oboe fagotto sassofono tenore saxello legni jazz klezmer reed clarinet bassoon saxophone tenor reeds anche clarinette hautbois basson ténor souffle growl scoop breath sax fiato vibrato anches glissando"),
    "World Winds": ("Ten wind instruments recorded note by note, from flute to didgeridoo, where the breath, the slide and the fall are part of the performance.", "Dieci strumenti a fiato registrati nota per nota, dal flauto al didgeridoo, dove il soffio, lo scivolo e la caduta fanno parte dell'esecuzione.", "world winds flute recorder ocarina harmonica didgeridoo breath vibrato fiati flauto dolce armonica soffio respiro venti flûte bec souffle vent digéridou scoop fall swell drone flauti armoniche flûtes glissando chute"),
    "World Plucks": ("Harps, a dan tranh, a psaltery, a strumstick and five thumb pianos, all recorded note by note, ring on after you let go of the key until they fade.", "Arpe, dan tranh, salterio, strumstick e cinque strumenti a lamelle, tutti registrati nota per nota: continuano a risuonare quando lasci il tasto, finché non si spengono.", "world plucks plucked harp harpes kalimba mbira nyunga dan tranh psaltery strumstick ring octave echo space tremolo arpa salterio risonanza eco spazio psaltérion résonance écho espace arpège pincé lamelles ottava"),
    "Choir": ("A choir that follows your hand, opening its mouths from a closed hum through oo and ah to ee, with up to five groups of singers overlapping.", "Un coro che canta quello che gli dice la mano: le bocche partono da un Mm chiuso, passano per Oo e Ah e arrivano a Ee; fino a cinque gruppi di voci si sovrappongono.", "choir vocal chorus vowel ah oo ee singers voices breath vibrato throat effort coro voce cantanti respiro gola chœur chorale voyelle voix chanteurs souffle gorge bocca labbra sforzo bouche lèvres"),
    "Bowed": ("A lone violin, whole string sections and a double bass, recorded note by note and playable in four or five ways depending on the instrument: bowed, straight, trembling, bouncing or plucked.", "Un violino solo, intere sezioni d'archi e un contrabbasso, registrati nota per nota e suonabili in quattro o cinque modi a seconda dello strumento: ad arco, con o senza vibrato, tremolante, rimbalzante o pizzicato.", "bowed strings violin violins violas cellos double bass arco pizzicato tremolo spiccato slide accent archi violino viole violoncelli contrabbasso archet cordes violon altos violoncelles contrebasse legato viola vibrato"),
    "Modular": ("A rack with two oscillators, noise, a folder and a filter, and cables you draw from envelopes, waves, dice and steps to whatever they should move; for sounds built by hand.", "Un rack con due oscillatori, rumore, un folder e un filtro, e cavi che tiri da inviluppi, onde, dadi e passi verso quello che devono muovere; per suoni costruiti a mano.", "modular rack cable patch oscillator filter folder wavefolder fm ring modulation sequencer steps lfo envelope random modulare cavi sintetizzatore passi casuale modulaire câbles séquenceur pas"),
    "Supersaw": ("Seven sawtooth waves slightly out of tune, doubled at a selectable interval and pushed through a resonant filter, for trance leads, wide chords and plucked drops.", "Sette onde a dente di sega leggermente scordate, raddoppiate a un intervallo a scelta e passate in un filtro risonante, per lead trance, accordi larghi e drop pluckati.", "supersaw sawtooth saw trance lead chord pluck gate detune sides resonance cutoff filter house drop synth sega scordata accordo largo filtro risonante scie désaccordée nappe dents large brillant résonance filtre"),
    "Atmos": ("A sounding landscape in three layers: a tuned bed, a real choir rebuilt from small grains, and weather made of wind, rain, sea and fire, for ambient scenes and long film textures.", "Un paesaggio sonoro in tre strati: un fondo intonato, un coro vero fatto di piccoli grani e un tempo di vento, pioggia, mare e fuoco, per atmosfere ambient e lunghe scene da film.", "atmosfera paesaggio ambient colonna sonora notte pioggia mare fuoco vento coro weather landscape atmosphere soundscape paysage pluie mer feu vent chœur météo rain wind sea fire choir sole nuit grillons"),
    "Pad Machine": ("Three clouds of sound in the corners of a sky and a star between them: drag it to blend the timbres at equal loudness, or let it travel on its own over a held chord.", "Tre nuvole di suono agli angoli di un cielo e una stella in mezzo: trascinala per fondere i timbri a pari volume, oppure lasciala viaggiare da sola su un accordo tenuto.", "pad machine clouds star sky ambient ensemble strings glass bells organ flutes choir stella cielo coro vetro campane nuages étoile ciel ambiance nappe cordes chœur archi organo fiati cloches verre"),
    "FM Lab": ("Electric pianos, glass bells, round basses and struck metal all come from six sine waves that shake each other in sixteen ways.", "Pianoforti elettrici, campane di vetro, bassi rotondi e metallo percosso nascono tutti da sei onde sinusoidali che si scuotono a vicenda in sedici modi.", "fm synthesis sine operator ratio level feedback algorithm electric piano bell bass tine metal basso algoritmo basse électrique synthèse sinusoïdale opérateur cloche sintesi operatore pianoforte elettrico campana metallo"),
    "Granular": ("Takes a sound apart into grains and plays it as a cloud: a choir, a note of a recorded instrument, or any file you drop on the window; for pads, rain of notes and sounds nobody else has.", "Scompone un suono in grani e lo suona come una nuvola: un coro, la nota di uno strumento registrato, o un file tuo lasciato cadere sulla finestra; per tappeti, piogge di note e suoni che non ha nessun altro.", "granular grains cloud texture freeze stretch sample drop pad ambient glitch scan reverse granulare grani nuvola tappeto texture nuage grains nappe étirer geler échantillon"),
    "Additive": ("Up to 128 pure sine waves make up every note, so two timbres can melt into each other, stretch into bell metal or be drawn by hand on the spectrum.", "Fino a 128 onde sinusoidali pure compongono ogni nota: due timbri possono fondersi, distendersi in metallo da campana o essere disegnati raggio per raggio sullo spettro.", "additive partials sine waves spectrum draw harmonics bell pad morph stretch bloom shimmer onde timbro parziali sinusoidali spettro armoniche campana metallo additif partiels spectre harmoniques cloche nappe métal dessin"),
    "Acid Bass": ("A squelchy mono bass with a filter that rings and screams, plus a sixteen-step line of notes, accents and slides for acid, electro and techno.", "Un basso mono che squilla, con un filtro che risuona e urla, più una linea di sedici passi con note, accenti e scivolate per acid, electro e techno.", "acid bass line squelch slide accent resonance diode ladder filter basso linea accento risonanza filtro basse glissando grésillement techno electro acido diodi sequenza passi acide filtre grille ligne séquenceur"),
}

# How to use it, for the guide: English and French.
HOW = {
"Chord Synth": (
    "Choose the key of the song on the circle and the kind of chord beside it, then play one key at a time. The small keyboard shows the notes that sound, and can be played too. Neighbours on the circle go well together. With **Scale Lock** on, every chord stays in the key. **Strum** rolls its notes out one after another, **Rhythm** repeats them in time with the song.",
    "Choisissez la tonalité du morceau sur le cercle et le type d'accord à côté, puis jouez une touche à la fois. Le petit clavier montre les notes qui sonnent, et se joue lui aussi. Les voisines sur le cercle vont bien ensemble. Avec **Scale Lock** activé, chaque accord reste dans la tonalité. **Strum** égrène ses notes l'une après l'autre, **Rhythm** les répète en rythme avec le morceau.",
),
"Lo-Fi Keys": (
    "Press an instrument to bring it into the light, and press it again to hear it. It sways with **Wobble**, gathers dust with **Vinyl** and falls into coarse squares with **Crush**: what you see is what you hear. **Warmth** softens it, **Space** puts it into a room. Long chords and few notes suit it best.",
    "Cliquez sur un instrument pour l'amener dans la lumière, et encore une fois pour l'entendre. Il ondule avec **Wobble**, se couvre de poussière avec **Vinyl** et se brise en carrés avec **Crush** : ce que vous voyez est ce que vous entendez. **Warmth** l'adoucit, **Space** le place dans une pièce. De longs accords et peu de notes lui vont le mieux.",
),
"Sub Bass": (
    "Play one note at a time. The handle beside the wave adds **Drive**, from a pure tone to a growl. In the last pane the large curve is how long the note rings, and the small one how far its pitch falls at the start, which is the thump of an 808: drag their handles. With **Legato** on, notes that overlap slide into each other for as long as **Glide**.",
    "Jouez une note à la fois. La poignée à côté de l'onde ajoute du **Drive**, d'un son pur à un grognement. Dans le dernier cadre, la grande courbe est la durée de la note, la petite la chute de sa hauteur au début, qui fait le coup d'une 808 : faites glisser leurs poignées. Avec **Legato** activé, les notes qui se chevauchent glissent l'une vers l'autre pendant la durée de **Glide**.",
),
"Club Synth": (
    "Five signs, five sounds: the handle beside each is how loud it is, and all the way down it is off. The pane on the right is the filter: drag its corner. On the Arp tab a chord that is held is played note by note in time with the song; on the Gate tab it is cut into a rhythm. **Punch** sharpens the start of every note.",
    "Cinq enseignes, cinq sons : la poignée à côté de chacune est son niveau, et tout en bas elle s'éteint. Le cadre de droite est le filtre : faites glisser son coin. Dans l'onglet Arp, un accord tenu est joué note après note en rythme avec le morceau ; dans l'onglet Gate, il est découpé en rythme. **Punch** rend plus net le début de chaque note.",
),
"Poly Analog": (
    "The first pane shows the two waves and what becomes of them together: the handle below blends them. Drag the corner of the filter to the side for where it closes, and up for how much it rings. The last pane holds two envelopes, one for the loudness and one for the filter: drag their points. **Drift** lets every note go its own way a little, as in old circuits.",
    "Le premier cadre montre les deux ondes et ce qu'elles deviennent ensemble : la poignée dessous les mélange. Faites glisser le coin du filtre sur le côté pour choisir où il se ferme, et vers le haut pour le faire résonner. Le dernier cadre contient deux enveloppes, une pour le volume et une pour le filtre : faites glisser leurs points. **Drift** laisse chaque note aller un peu de son côté, comme dans les vieux circuits.",
),
"Wavetable": (
    "Each landscape is a row of waves, and the bright line is the one that is heard: drag its handle to walk through them, and press the arrows beside the name for another landscape. **Motion** is how much the sound moves by itself. On the Env and LFO tabs, **Dest** says what they move: the pitch, the filter, the place in the landscape, the level or the panorama.",
    "Chaque paysage est une rangée d'ondes, et la ligne lumineuse est celle que l'on entend : faites glisser sa poignée pour les traverser, et cliquez sur les flèches à côté du nom pour un autre paysage. **Motion** règle combien le son bouge tout seul. Dans les onglets Env et LFO, **Dest** dit ce qu'ils déplacent : la hauteur, le filtre, l'endroit du paysage, le niveau ou le panorama.",
),
"Mello": (
    "Three tapes run under every key. The arrows beside a picture change who plays on that tape, and the bright line on the ribbon is how loud it is: drag its end. A note lasts eight seconds, as long as its tape: lift the key and press it again to wind it back. **Tape** wears all of it at once; **Wow**, **Flutter** and **Hiss** do it one by one.",
    "Trois bandes défilent sous chaque touche. Les flèches à côté d'une image changent qui joue sur cette bande, et la ligne lumineuse indique son niveau : faites glisser son extrémité. Une note dure huit secondes, autant que sa bande : relevez la touche et pressez-la de nouveau pour la rembobiner. **Tape** use tout à la fois ; **Wow**, **Flutter** et **Hiss** le font un par un.",
),
"Workstation": (
    "Start from a preset of the kind of music you make, then change one row at a time: the family of its sound, its level, its place from left to right and its octave. A bell an octave up over a soft pad is already half a melody. The **Range** of a row gives it only the low or the high keys, and **Vel** how much it answers your touch.",
    "Partez d'un préréglage de votre style, puis changez une ligne à la fois : la famille du son, son niveau, sa place de gauche à droite et son octave. Une cloche une octave au-dessus d'une nappe douce, c'est déjà une demi-mélodie. **Range** ne donne à une ligne que les touches graves ou aiguës, **Vel** combien elle répond à votre jeu.",
),
"Strings": (
    "Press a desk to hear it alone, and once more to hear all of them: violins and violas for the melody, cellos and basses for what carries it. The words below are the ways to play: **Sustain** for long notes, **Legato** to tie them, **Pizzicato** plucked, **Spiccato** short and bouncing, **Tremolo** trembling. The modulation wheel makes them swell. **Ensemble** chooses a chamber group or the symphony.",
    "Cliquez sur un pupitre pour l'entendre seul, et encore une fois pour les entendre tous : violons et altos pour la mélodie, violoncelles et contrebasses pour ce qui la porte. Les mots dessous sont les façons de jouer : **Sustain** pour les notes longues, **Legato** pour les lier, **Pizzicato** pincé, **Spiccato** court et rebondi, **Tremolo** tremblant. La molette de modulation les fait enfler. **Ensemble** choisit le groupe de chambre ou l'orchestre.",
),
"Electric Bass": (
    "Play it from the keys, or press the strings on the neck: nearer to the bridge the stroke is harder. Drag the upper handle to move the pickup from the neck, round and full, to the bridge, clear and biting; the lower one lays the palm on the strings and shortens every note. **Artic** chooses fingers, pick or slap, **Voicing** the bass straight into the mixer or through an amplifier.",
    "Jouez-la au clavier, ou pressez les cordes sur le manche : plus près du chevalet, le coup est plus fort. Faites glisser la poignée du haut pour amener le micro du manche, rond et plein, au chevalet, clair et mordant ; celle du bas pose la paume sur les cordes et raccourcit chaque note. **Artic** choisit doigts, médiator ou slap, **Voicing** la basse directe dans la console ou à travers un ampli.",
),
"Studio Drums": (
    "Put it on an instrument track. The keys follow the General MIDI layout, so most drum patterns play at once. Press a drum or a cymbal to hear it, lower down for a harder blow; its other sounds stand below, such as the rimshot of the snare or the bell of the ride. **Studio**, **Rock** and **Brushes** are three recorded kits. **Close**, **Overhead** and **Room** are the faders of their microphones.",
    "Placez-le sur une piste d'instrument. Les touches suivent la disposition General MIDI, et presque tous les rythmes jouent aussitôt. Cliquez sur un fût ou une cymbale pour l'entendre, plus bas pour un coup plus fort ; ses autres sons se trouvent dessous, comme le rimshot de la caisse claire ou la cloche de la ride. **Studio**, **Rock** et **Brushes** sont trois batteries enregistrées. **Close**, **Overhead** et **Room** sont les faders de leurs micros.",
),
"Grand Piano": (
    "Put it on an instrument track and play. A string that is pressed in the picture sounds, and a drag sweeps over them as a hand inside the piano would. The handle of the red felt brings it up under the hammers, for a soft and intimate piano; the one above opens and closes the lid. **Resonance** is how much the other strings sing along, **Velocity** how the keys answer your touch.",
    "Placez-le sur une piste d'instrument et jouez. Une corde pressée dans l'image sonne, et en glissant vous les effleurez comme une main dans le piano. La poignée du feutre rouge l'amène sous les marteaux, pour un piano doux et intime ; celle du haut ouvre et ferme le couvercle. **Resonance** règle combien les autres cordes chantent avec, **Velocity** comment les touches répondent à votre jeu.",
),
"Better 1 or 2": (
    "Put it on a track, play the song and press what is playing: a voice, drums, a bass, keys and guitars or a whole song. Two records take turns, a bar each. Press one to stay on it, then press **This one** under the one you like better, or **No difference**. Both are always equally loud, so that you choose the sound and not the volume.\n\nAfter twelve answers the star shows what you like. **Before** and **After** compare it with the sound as it was, **Ask me more** goes on, and **Back** takes an answer back. The knobs below it are what it has found: **Bright**, **Full**, **Punch**, **Distance** and **Dirt** can be moved by hand at any time.",
    "Placez-le sur une piste, lancez le morceau et indiquez ce qui joue : une voix, une batterie, une basse, des claviers et guitares ou un morceau entier. Deux disques jouent à tour de rôle, une mesure chacun. Cliquez sur l'un pour y rester, puis sur **This one** sous celui que vous préférez, ou sur **No difference**. Les deux ont toujours le même volume : vous choisissez le son, pas le niveau.\n\nAprès douze réponses, l'étoile montre ce que vous aimez. **Before** et **After** le comparent au son d'origine, **Ask me more** continue, et **Back** retire une réponse. Les boutons en dessous sont ce qu'il a trouvé : **Bright**, **Full**, **Punch**, **Distance** et **Dirt** se règlent aussi à la main à tout moment.",
),
"HalfTime": (
    "Put it on the Mixer track of a beat or a melody and press Play. **Slower** sets the speed and **Loop** how often the track catches up with the song. **Keep Lows** and **Keep Highs** leave the kick and the hats in time while the rest drags, **Reverse** plays each loop backwards from its start, and **Fade** smooths the seam between two loops. While the song is stopped, everything goes through unchanged.",
    "Placez-le sur la piste Mixer d'un beat ou d'une mélodie et lancez la lecture. **Slower** règle la vitesse et **Loop** la fréquence à laquelle la piste rattrape le morceau. **Keep Lows** et **Keep Highs** laissent la grosse caisse et les charleys en place pendant que le reste ralentit, **Reverse** lit chaque boucle à l'envers depuis son début, et **Fade** adoucit le raccord entre deux boucles. Quand le morceau est arrêté, tout passe sans changement."),
"Beat Shaper": (
    "The upper lane is time and the lower one is volume, over one loop of the song (**Length**). A level line at the top is normal speed; a slope down is slower, and the steeper it gets the slower, until it runs backwards; a slope up is faster; a step repeats what was played that far back. In the volume lane, the lower the line the softer the sound.\n\nClick a lane to add a point and drag it, drag across the lane to paint steps on the **Grid**, drag the small ring in the middle of a line to bend it, and double-click or right-click a point to remove it. Hold Shift to leave the grid. Below are thirty-six loops: click one to play it, drag it onto another to copy it there, **Reset** brings back the loop it came with and **Clear** empties it. Your loops are saved with the song and Undo takes them back.\n\nTo play the loops with notes, add **ML MIDI Out** to the Channel Rack, match its output port to **MIDI In** in the effect's host settings and write the notes in its Piano Roll: MIDI note 48 is the first loop and 83 the last. With **Notes** on Hold a loop plays while its key is down, with Latch until the next key. **Smooth** rounds the steps, and **Time** and **Volume** set how much of each curve is heard. While the song is stopped, everything goes through unchanged.",
    "La piste du haut est le temps, celle du bas le volume, sur une boucle du morceau (**Length**). Une ligne plate tout en haut est la vitesse normale ; une pente vers le bas ralentit, de plus en plus jusqu'à jouer à l'envers ; une pente vers le haut accélère ; une marche répète ce qui a été joué autant de temps auparavant. Dans la piste du volume, plus la ligne est basse, plus le son est doux.\n\nCliquez dans une piste pour ajouter un point et faites-le glisser, glissez en travers de la piste pour peindre des marches sur la grille (**Grid**), tirez le petit anneau au milieu d'une ligne pour la courber, et double-cliquez ou cliquez droit sur un point pour l'enlever. Maintenez Maj pour quitter la grille. En dessous se trouvent trente-six boucles : cliquez pour en jouer une, glissez-la sur une autre pour l'y copier, **Reset** rend la boucle d'origine et **Clear** la vide. Vos boucles sont enregistrées avec le morceau et Annuler les reprend.\n\nPour jouer les boucles avec des notes, ajoutez **ML MIDI Out** au Channel Rack, accordez son port de sortie avec **MIDI In** dans les réglages d'hôte de l'effet et écrivez les notes dans son Piano Roll : la note MIDI 48 est la première boucle et 83 la dernière. Avec **Notes** sur Hold, une boucle joue tant que sa touche est enfoncée, avec Latch jusqu'à la touche suivante. **Smooth** arrondit les marches, et **Time** et **Volume** règlent la part de chaque courbe. Quand le morceau est arrêté, tout passe sans changement."),
"Dynamic EQ": (
    "Double-click the graph to add a band and drag its number to set its frequency and gain; the wheel makes it wider or narrower, and a double-click on the number turns it off. The tabs 1 to 8 show the same bands as knobs.\n\nTurn **Range** to make a band move: when the sound at its own frequencies goes over **Threshold**, the band moves towards the small ring, down to tame a harsh note or up to lift an attack, and comes back. The white dot is where it is now. **Listen To** set to Sidechain makes it follow another track instead, for example to make room for the kick. **Channel** works on the middle or the sides alone. **Linear** keeps the phase and delays the track by about 85 ms, which AQUILA compensates; choose Zero Latency while you record.",
    "Double-cliquez sur le graphique pour ajouter une bande et faites glisser son numéro pour régler sa fréquence et son gain ; la molette l'élargit ou la resserre, et un double clic sur le numéro l'éteint. Les onglets 1 à 8 montrent les mêmes bandes en boutons.\n\nTournez **Range** pour qu'une bande bouge : quand le son dans ses propres fréquences dépasse **Threshold**, la bande va vers le petit anneau, vers le bas pour calmer une note agressive ou vers le haut pour relever une attaque, puis revient. Le point blanc montre où elle est. **Listen To** sur Sidechain lui fait suivre une autre piste, par exemple pour laisser la place à la grosse caisse. **Channel** agit sur le centre ou les côtés seuls. **Linear** garde la phase et retarde la piste d'environ 85 ms, qu'AQUILA compense ; choisissez Zero Latency pendant l'enregistrement."),
"Maximizer": (
    "Put it last on the Master. Raise **Gain** until the song is as loud as you like: nothing goes over **Ceiling**, not even between the samples when **True Peak** is on. Keep the reduction to a few dB if you want the drums to stay alive. **Character** chooses how: Transparent only turns down, Punch keeps the attacks, Dynamic is in between, Crisp is the loudest and adds some edge. With **Release** on Auto it lets go quickly after a hit and slowly after a loud passage. Press **Same Loudness** to compare with the sound before at the same volume. LUFS is the loudness of the last three seconds.",
    "Placez-le en dernier sur le Master. Montez **Gain** jusqu'à la puissance voulue : rien ne dépasse **Ceiling**, même entre les échantillons quand **True Peak** est actif. Gardez la réduction à quelques dB pour que la batterie reste vivante. **Character** choisit la manière : Transparent ne fait que baisser, Punch garde les attaques, Dynamic est entre les deux, Crisp est le plus fort et ajoute du mordant. Avec **Release** sur Auto, il relâche vite après un coup et lentement après un passage fort. Appuyez sur **Same Loudness** pour comparer avec le son d'avant au même volume. LUFS est la sonie des trois dernières secondes."),
"Multiband Comp": (
    "Each coloured zone is a band: the colour rises with its level, the line across it is its threshold and what hangs from the top is how much it is turned down. Drag the line, and drag the upright lines to move the crossovers; the wheel over a band changes its gain. The tabs 1 to 6 have the rest: **Compress** turns down what is over the line, **Expand** what is under it, and **Solo** plays a band alone.\n\n**Link Bands** makes them move together, which keeps the tone of a full mix. **Look Ahead** catches faster attacks and delays the track by that much, which AQUILA compensates. **Auto Gain** gives back about half of what the threshold and ratio take. **Listen To** set to Sidechain follows another track.",
    "Chaque zone colorée est une bande : la couleur monte avec son niveau, la ligne qui la traverse est son seuil, et ce qui pend du haut montre de combien elle est baissée. Faites glisser la ligne, et les traits verticaux pour déplacer les fréquences de coupure ; la molette sur une bande change son gain. Les onglets 1 à 6 ont le reste : **Compress** baisse ce qui dépasse la ligne, **Expand** ce qui est dessous, et **Solo** fait entendre une bande seule.\n\n**Link Bands** les fait bouger ensemble, ce qui garde la couleur d'un mix complet. **Look Ahead** attrape des attaques plus rapides et retarde la piste d'autant, ce qu'AQUILA compense. **Auto Gain** rend environ la moitié de ce que le seuil et le ratio enlèvent. **Listen To** sur Sidechain suit une autre piste."),
"Analog Drive": (
    "**Model** chooses what bends the sound: Valve is round and gets fuller the louder it is played, Tape softens the highs first, Console is the most discreet, Preamp is the roughest, Transformer works on the lows. Turn **Drive** up; with **Auto Gain** the level stays about the same, so you hear the colour and not the volume. **Punish** pushes much harder. **Bias** moves the sound off centre and adds the even harmonics.\n\nThe picture shows the curve, thick where the sound reaches it now, and the harmonics a tone as loud as your sound would get. **Tone** tips it darker or brighter, the cuts work after the drive, and **Mix** keeps some of the clean sound. It delays the track by 32 samples, which AQUILA compensates.",
    "**Model** choisit ce qui déforme le son : Valve est rond et s'épaissit quand on joue plus fort, Tape adoucit d'abord les aigus, Console est le plus discret, Preamp le plus rugueux, Transformer agit sur les graves. Montez **Drive** ; avec **Auto Gain** le niveau reste à peu près le même, on entend donc la couleur et non le volume. **Punish** pousse beaucoup plus fort. **Bias** décentre le son et ajoute les harmoniques paires.\n\nL'image montre la courbe, épaisse là où le son l'atteint maintenant, et les harmoniques qu'aurait une note aussi forte que votre son. **Tone** penche vers le sombre ou le brillant, les coupures agissent après la saturation, et **Mix** garde une part du son propre. Il retarde la piste de 32 échantillons, ce qu'AQUILA compense."),
"Multi Echo": (
    "**Style** chooses the machine: Tape wobbles and softens, Analog is dark, Digital is clean, Slap answers once, Dub sings when pushed and Ping-Pong goes from side to side. With **Sync** on Tempo the echoes follow the song at the **Division** you choose; on Free, **Time** sets them in milliseconds. In the picture the left side stands up from the line and the right side hangs from it.\n\n**Groove** moves every second echo early or late. **Diffuse** turns the echoes into a cloud, **Duck** keeps them low while the sound plays and lets them out in the pauses, and **Freeze** repeats what is in the loop for as long as it is on. Above 100% **Feedback** the echoes grow until they sing, and never run away. Turn **Mix** to 100% when you use it on a send.",
    "**Style** choisit la machine : Tape ondule et adoucit, Analog est sombre, Digital est net, Slap répond une seule fois, Dub chante quand on le pousse et Ping-Pong va d'un côté à l'autre. Avec **Sync** sur Tempo, les échos suivent le morceau selon la **Division** choisie ; sur Free, **Time** les règle en millisecondes. Dans l'image, le côté gauche monte depuis la ligne et le côté droit en descend.\n\n**Groove** avance ou retarde un écho sur deux. **Diffuse** change les échos en nuage, **Duck** les garde bas pendant que le son joue et les laisse sortir dans les pauses, et **Freeze** répète ce qui est dans la boucle tant qu'il est actif. Au-delà de 100 % de **Feedback**, les échos grandissent jusqu'à chanter, sans jamais s'emballer. Mettez **Mix** à 100 % quand vous l'utilisez sur un départ."),
"Lo-Fi Box": (
    "Drag the six corners of the hexagon: the further out, the more of it. **Noise** is there only while something plays, so the pauses stay silent; **Wobble** wavers the pitch, **Distort** warms and bends, **Crush** takes bits and samples away, **Space** puts the sound in a small room and **Wear** darkens it, narrows it and makes it skip. A double-click puts a corner back.\n\n**Amount** turns all six at once: the filled shape is what you hear of the outline you set, and at 0% the sound is untouched. Automate it to age a part and bring it back.",
    "Faites glisser les six coins de l'hexagone : plus on s'éloigne du centre, plus il y en a. **Noise** n'est là que pendant que quelque chose joue, les pauses restent donc silencieuses ; **Wobble** fait onduler la hauteur, **Distort** réchauffe et déforme, **Crush** enlève des bits et des échantillons, **Space** place le son dans une petite pièce et **Wear** l'assombrit, le resserre et le fait sauter. Un double clic remet un coin à sa place.\n\n**Amount** tourne les six à la fois : la forme pleine est ce qu'on entend du contour réglé, et à 0 % le son est intact. Automatisez-le pour vieillir une partie et la faire revenir."),
"Resonator": (
    "Everything that goes through makes the notes in the picture ring: put it on drums and they play a chord. Choose **Root**, **Octave** and **Chord**; when you change them, the old notes ring out while the new ones begin, so you can automate the harmony of a song. With **Tuned By** on Notes, the notes you play tune it instead: add **ML MIDI Out** to the Channel Rack and match its output port to **MIDI In** in the effect's host settings.\n\n**Material** is a string, a tube, which is hollower, or a bell, whose overtones are not in tune with each other. **Ring** is how long the notes last, **Damp** how soon they get darker, and **Drift** lets the two sides sway apart a little.",
    "Tout ce qui passe fait résonner les notes de l'image : placez-le sur une batterie et elle joue un accord. Choisissez **Root**, **Octave** et **Chord** ; quand vous les changez, les anciennes notes s'éteignent pendant que les nouvelles commencent, vous pouvez donc automatiser l'harmonie d'un morceau. Avec **Tuned By** sur Notes, ce sont les notes jouées qui l'accordent : ajoutez **ML MIDI Out** au Channel Rack et accordez son port de sortie avec **MIDI In** dans les réglages d'hôte de l'effet.\n\n**Material** est une corde, un tube, plus creux, ou une cloche, dont les harmoniques ne sont pas justes entre elles. **Ring** est la durée des notes, **Damp** la vitesse à laquelle elles s'assombrissent, et **Drift** laisse les deux côtés s'écarter un peu."),
"Resonance": (
    "It listens for frequencies that stick out of the sound, such as a whistling room, a harsh vowel or a ringing snare, and turns down only those, only while they are there. The curve hangs from the line where it works. Drag the two handles to choose the part of the sound it may touch.\n\nRaise **Depth** until the harshness is gone, press **Delta** to hear only what is taken away, and lower **Depth** if you hear the melody in it. **Sharpness** compares each frequency with closer or wider neighbours, **Selectivity** is how far one has to stick out. It delays the track by 43 ms, which AQUILA compensates, so use it while mixing and not while recording.",
    "Il cherche les fréquences qui dépassent du son, comme une pièce qui siffle, une voyelle agressive ou une caisse claire qui sonne, et baisse seulement celles-là, seulement quand elles sont là. La courbe pend de la ligne là où il travaille. Faites glisser les deux poignées pour choisir la partie du son qu'il peut toucher.\n\nMontez **Depth** jusqu'à ce que l'agressivité disparaisse, appuyez sur **Delta** pour n'entendre que ce qui est enlevé, et baissez **Depth** si vous y entendez la mélodie. **Sharpness** compare chaque fréquence à des voisines plus proches ou plus larges, **Selectivity** est de combien elle doit dépasser. Il retarde la piste de 43 ms, ce qu'AQUILA compense : utilisez-le au mixage et non à l'enregistrement."),
"Upright": (
    "The window is the piano with its front taken off: play the strings with the mouse, harder towards the bottom. Drag the rail with the felt: the lower it hangs, the softer and darker the hammers land. **Detune** pulls the strings of each key apart, a little for warmth and a lot for a saloon; **Hammer** goes from soft felt to tacks and **Strike** moves the place where they hit.\n\n**Mechanics** is how much you hear of keys, hammers and pedal, **Cabinet** how much the wood answers, and **Room** moves the microphone away. **Age** makes each key a little different from its neighbours. With the wheel, **Wheel Wow** bends the whole piano like a worn record.",
    "La fenêtre est le piano sans son panneau avant : jouez les cordes à la souris, plus fort vers le bas. Faites glisser la barre du feutre : plus il descend, plus les marteaux tombent doucement et sombrement. **Detune** écarte les cordes de chaque touche, un peu pour la chaleur et beaucoup pour un saloon ; **Hammer** va du feutre doux aux punaises et **Strike** déplace l'endroit de la frappe.\n\n**Mechanics** est ce qu'on entend des touches, des marteaux et de la pédale, **Cabinet** la réponse du bois, et **Room** éloigne le micro. **Age** rend chaque touche un peu différente de ses voisines. Avec la molette, **Wheel Wow** fait onduler tout le piano comme un disque usé."),
"Electric Piano": (
    "**Model** chooses what the hammer strikes: a tine, a reed, or the string of a clav. In the picture, drag the copper pickup: closer to the metal is **Bark**, up and down is **Symmetry**. The curve beside it shows why: the further a swing runs along it, the more overtones you hear. Play hard and it barks, play softly and it stays round.\n\n**Bell** is the bright part of the attack, **Damper** how long a key rings after you let it go, and **Pickups** chooses what the clav listens to. **Tremolo** goes from side to side with **Side to Side** up; the amplifier is **Drive** and **Speaker**.",
    "**Model** choisit ce que frappe le marteau : une tige, une anche ou la corde d'un clav. Dans l'image, faites glisser le capteur de cuivre : plus près du métal, c'est **Bark**, vers le haut ou le bas, **Symmetry**. La courbe à côté montre pourquoi : plus une oscillation la parcourt, plus on entend d'harmoniques. Jouez fort et il aboie, jouez doucement et il reste rond.\n\n**Bell** est la partie brillante de l'attaque, **Damper** la durée du son après avoir lâché la touche, et **Pickups** choisit ce qu'écoute le clav. **Tremolo** va d'un côté à l'autre quand **Side to Side** est monté ; l'amplificateur, c'est **Drive** et **Speaker**."),
"Toy Keys": (
    "**Model** chooses one of six instruments, and the picture shows it: click a bar, a rod or a bell to play it. On the bars, drag the mallet: in the middle it is round, at the end it is thin and bright, which is **Strike**. **Mallet** goes from wool to brass.\n\n**Shimmer** adds a soft octave above, **Box** is the wooden case, and **Damper** how long a note rings after you let it go. On the vibraphone **Motor** opens and closes the tubes at **Motor Speed**. **Echo** follows the tempo of the song.",
    "**Model** choisit l'un des six instruments, et l'image le montre : cliquez sur une lame, une tige ou une cloche pour la jouer. Sur les lames, faites glisser la mailloche : au milieu le son est rond, au bout il est fin et brillant, c'est **Strike**. **Mallet** va de la laine au laiton.\n\n**Shimmer** ajoute une octave douce au-dessus, **Box** est la caisse de bois, et **Damper** la durée d'une note après l'avoir lâchée. Sur le vibraphone, **Motor** ouvre et ferme les tubes à la vitesse **Motor Speed**. **Echo** suit le tempo du morceau."),
"Acoustic Bass": (
    "**Model** chooses a plucked double bass, a bowed one or an acoustic bass guitar. Click the strings to play them, and drag the hand or the bow along them: near the bridge the sound is nasal, over the board it is round. That is **Place**.\n\n**Growl** is the string that touches the board when you dig in, **Fingers** the noise of the hands. With **Keys** on Legato, notes that overlap stay on one string and slide to each other for as long as **Glide**; **Slide** lets notes come in from below. For the bow, **Bow Start** and **Bow Pressure** are in the Edit tab.",
    "**Model** choisit une contrebasse pincée, une contrebasse à l'archet ou une basse acoustique. Cliquez sur les cordes pour les jouer, et faites glisser la main ou l'archet le long d'elles : près du chevalet le son est nasal, au-dessus de la touche il est rond. C'est **Place**.\n\n**Growl** est la corde qui touche le bois quand on attaque fort, **Fingers** le bruit des mains. Avec **Keys** sur Legato, les notes qui se chevauchent restent sur une corde et glissent de l'une à l'autre pendant **Glide** ; **Slide** fait arriver les notes par en dessous. Pour l'archet, **Bow Start** et **Bow Pressure** sont dans l'onglet Edit."),
"Acoustic Guitar": (
    "**Strings** chooses steel, nylon or twelve strings. With **Chord** set, one key holds a whole chord in a grip that a hand can reach: the dots on the neck show it, and its name stands in the corner. With **Rhythm** set, the hand plays it in time with the song for as long as the key is down; hold another key and it changes chord without losing the beat.\n\nClick the strings to play them, and drag the pick to choose where they are plucked. **Pick** goes from a thumb to a hard pick, **Strum Time** is how long the hand takes across the strings, **Stroke** its direction, **Capo** holds all the strings at a fret, and **Human** keeps two strokes from being the same.",
    "**Strings** choisit des cordes en acier, en nylon ou douze cordes. Avec **Chord**, une seule touche tient un accord entier dans une position qu'une main peut atteindre : les points sur le manche la montrent, et son nom est dans le coin. Avec **Rhythm**, la main le joue en rythme avec le morceau tant que la touche est enfoncée ; tenez une autre touche et elle change d'accord sans perdre le temps.\n\nCliquez sur les cordes pour les jouer, et faites glisser le médiator pour choisir où elles sont pincées. **Pick** va du pouce au médiator dur, **Strum Time** est le temps que met la main à traverser les cordes, **Stroke** sa direction, **Capo** tient toutes les cordes à une case, et **Human** évite que deux coups soient identiques."),
"Electric Guitar": (
    "**Coil** chooses a thin single coil or a fuller humbucker, and a click on a pickup in the picture switches it on: near the bridge the sound bites, near the neck it is round. **Drive** goes from clean to lead, and **Palm Mute** lays the edge of the hand on the strings.\n\nWith **Chord** set, one key holds a whole chord; with **Rhythm** set, the hand plays it in time with the song. **Harmonic** makes the strings ring like bells, or squeal with Pinch. Drag the pick to choose where the strings are struck. **Two Takes** in the Amp tab adds a second guitarist on the other side, and **Wheel Mute** in the Mod tab puts the palm under the modulation wheel.",
    "**Coil** choisit un simple bobinage fin ou un humbucker plus plein, et un clic sur un micro de l'image l'allume : près du chevalet le son mord, près du manche il est rond. **Drive** va du son clair au solo, et **Palm Mute** pose le bord de la main sur les cordes.\n\nAvec **Chord**, une seule touche tient un accord entier ; avec **Rhythm**, la main le joue en rythme avec le morceau. **Harmonic** fait sonner les cordes comme des cloches, ou les fait crier avec Pinch. Faites glisser le médiator pour choisir où les cordes sont frappées. **Two Takes**, dans l'onglet Amp, ajoute un second guitariste de l'autre côté, et **Wheel Mute**, dans l'onglet Mod, met la paume sous la molette de modulation."),
"Tilt EQ": (
    "Drag the white point sideways to choose the **Pivot**, and a blue one up or down for the **Tilt**: one side rises as the other falls. **Sub** and **Air** are the two ends, moved by themselves.\n\nStart with one or two decibels: on a whole song that is a lot.",
    "Glissez le point blanc de côté pour choisir **Pivot**, et un point bleu vers le haut ou le bas pour **Tilt** : un côté monte quand l'autre descend. **Sub** et **Air** sont les deux extrémités, réglées à part.\n\nCommencez par un ou deux décibels : sur un morceau entier, c'est beaucoup."),
"Tube Program EQ": (
    "Drag **B** for **Low Boost** and **C** for **Low Cut**. Used together at the same **Low Freq** they leave the bass full and take away the mud above it. **H** is **High Boost**, and **High Freq** says where it begins.\n\n**Color** adds the transformers: a little warmth, more of it the louder you play.",
    "Glissez **B** pour **Low Boost** et **C** pour **Low Cut**. Ensemble, à la même **Low Freq**, ils laissent la basse pleine et enlèvent la boue au-dessus. **H** est **High Boost**, et **High Freq** dit où il commence.\n\n**Color** ajoute les transformateurs : un peu de chaleur, davantage quand on joue fort."),
"Console EQ": (
    "Drag the four points: sideways for the frequency, up and down for the gain. The bands get narrower as you push them, so a small move stays gentle and a large one is precise.\n\n**HPF** and **LPF** cut what lies below and above. **Topology** goes from Clean to Warm, which thickens the sound as it gets louder.",
    "Glissez les quatre points : de côté pour la fréquence, vers le haut ou le bas pour le gain. Les bandes se resserrent quand on les pousse : un petit geste reste doux, un grand est précis.\n\n**HPF** et **LPF** coupent ce qui est en dessous et au-dessus. **Topology** va de Clean à Warm, qui épaissit le son quand il devient fort."),
"Graphic 31": (
    "Drag across the bars to draw the curve in one stroke. The last one, **OUT**, is the level of everything.\n\nSwitch between **A** and **B** to hear whether the new curve is really better, and not only louder.",
    "Glissez sur les barres pour dessiner la courbe d'un seul geste. La dernière, **OUT**, est le niveau de l'ensemble.\n\nPassez de **A** à **B** pour entendre si la nouvelle courbe est vraiment meilleure, et pas seulement plus forte."),
"Tube Comp": (
    "Drag **T** along the curve for the **Threshold** and **R** for the **Ratio**, which grows by itself with the level. One or two decibels of reduction are enough.\n\n**Link** keeps left and right together, **Matrix** works on the middle and the sides instead. **SC High-Pass** lets the kick through without pulling the whole mix down.",
    "Glissez **T** le long de la courbe pour **Threshold** et **R** pour **Ratio**, qui grandit tout seul avec le niveau. Un ou deux décibels de réduction suffisent.\n\n**Link** garde la gauche et la droite ensemble, **Matrix** travaille plutôt le centre et les côtés. **SC High-Pass** laisse passer la grosse caisse sans écraser tout le mixage."),
"Diode Comp": (
    "Drag **T** and **R** on the curve. With **Release** on Fast it breathes with the rhythm, on Auto it follows the music.\n\n**Drive** adds the harmonics of the diodes, from a little grain to a clear edge.",
    "Glissez **T** et **R** sur la courbe. Avec **Release** sur Fast il respire avec le rythme, sur Auto il suit la musique.\n\n**Drive** ajoute les harmoniques des diodes, d'un peu de grain à un vrai mordant."),
"Expander": (
    "**Mode** Down lowers what is below the **Threshold**, Up lifts what is above it, Both does the two. Drag **T** along the diagonal, and **D** or **U** for how much.\n\n**Look Ahead** opens before the sound arrives, so that no beginning is lost. **Hyst** keeps it from flickering. With **Key** on Side it listens to the track sent to its sidechain.",
    "**Mode** Down baisse ce qui est sous **Threshold**, Up monte ce qui est au-dessus, Both fait les deux. Glissez **T** le long de la diagonale, et **D** ou **U** pour la quantité.\n\n**Look Ahead** ouvre avant que le son arrive, pour ne perdre aucune attaque. **Hyst** l'empêche de trembler. Avec **Key** sur Side, il écoute la piste envoyée dans son sidechain."),
"Glue VCA": (
    "Put it on the Master or on the drums, and drag **T** until the reduction moves two or three decibels on the loudest parts. An **Attack** of 10 ms or more lets the kick through; choose a **Release** that lets it come back before the next beat.\n\n**SC Tilt** makes it listen less to the bass, and **Mix** blends in the sound as it was.",
    "Mettez-le sur le Master ou sur la batterie, et glissez **T** jusqu'à ce que la réduction bouge de deux ou trois décibels sur les passages les plus forts. Une **Attack** de 10 ms ou plus laisse passer la grosse caisse ; choisissez un **Release** qui revient avant le temps suivant.\n\n**SC Tilt** lui fait moins écouter les graves, et **Mix** mélange le son d'origine."),
"Clip Pro": (
    "Raise **Drive** until the tips of the peaks reach the bend of the curve. Soft rounds them, Hard cuts them, Cubic lies between, and Fold turns them back for a wild sound.\n\n**Split** treats lows and highs apart; the point under the bars says where they part. **Delta** lets you hear only what is taken off: hits are fine, words are not.",
    "Montez **Drive** jusqu'à ce que la pointe des crêtes atteigne le coude de la courbe. Soft les arrondit, Hard les coupe, Cubic est entre les deux, et Fold les replie pour un son sauvage.\n\n**Split** traite à part les graves et les aigus ; le point sous les barres dit où ils se séparent. **Delta** fait entendre seulement ce qui est enlevé : des coups, c'est bien ; des mots, non."),
"Preamp": (
    "Choose a **Model** and push **Gain** on the curve: the bars show which harmonics it adds, and **Bias** makes them more even or more odd. **Auto Gain** keeps the loudness, so that you judge the colour and not the volume.\n\n**Pad** lowers a hot signal before it goes in. **Polarity** turns it over when two microphones cancel each other.",
    "Choisissez un **Model** et poussez **Gain** sur la courbe : les barres montrent les harmoniques ajoutées, et **Bias** les rend plus paires ou plus impaires. **Auto Gain** garde le volume, pour juger la couleur et non la force.\n\n**Pad** baisse un signal trop fort avant l'entrée. **Polarity** le retourne quand deux micros s'annulent."),
"Tube Warmth": (
    "Drag the points on the curve for **Drive** and **Bias**: bias turns odd harmonics into even ones, which sound rounder. **Sag** lets the supply give way on loud parts, as in an old amplifier.\n\n**Emphasis** keeps the highs clean while the body gets warm. A higher **Oversample** is cleaner and costs more.",
    "Glissez les points de la courbe pour **Drive** et **Bias** : le bias change des harmoniques impaires en paires, plus rondes. **Sag** laisse l'alimentation fléchir sur les passages forts, comme dans un vieil ampli.\n\n**Emphasis** garde les aigus propres pendant que le corps se réchauffe. Un **Oversample** plus haut est plus propre et coûte plus."),
"Bitcrush Pro": (
    "Drag **Bits** for grain and **Rate** for the hollow ring of an early sampler: the stairs show what is left of the wave.\n\n**Anti-Alias** takes away the false notes, **Dither** turns the grain into hiss, **Jitter** makes the clock unsteady. **Filter** and **Resonance** close the top as those machines did.",
    "Glissez **Bits** pour le grain et **Rate** pour le son creux d'un vieil échantillonneur : l'escalier montre ce qui reste de l'onde.\n\n**Anti-Alias** enlève les fausses notes, **Dither** change le grain en souffle, **Jitter** rend l'horloge instable. **Filter** et **Resonance** ferment les aigus comme ces machines."),
"Plate": (
    "Drag the edge of the plate for its **Size**, and the felt on it for **Damping**: more felt is darker and shorter. **Decay** is how long it rings.\n\n**Pre-Delay** leaves a word clear before the reverb answers, **Low Cut** keeps the bass out of it. On a send, set **Mix** to 100 %.",
    "Glissez le bord de la plaque pour **Size**, et le feutre posé dessus pour **Damping** : plus de feutre, c'est plus sombre et plus court. **Decay** est la durée.\n\n**Pre-Delay** laisse un mot clair avant la réponse de la réverbe, **Low Cut** en écarte les graves. Sur un envoi, mettez **Mix** à 100 %."),
"Room Verb": (
    "Drag the wall for the **Size** and the source in front for the **Pre-Delay**. **Early/Late** goes from the first echoes of the walls to the tail behind them: early puts a sound in a place, late sets it far away.\n\n**Depth** is how much room there is, **Width** how far it reaches to the sides.",
    "Glissez le mur pour **Size** et la source devant pour **Pre-Delay**. **Early/Late** va des premiers échos des murs à la queue derrière eux : early place un son quelque part, late l'éloigne.\n\n**Depth** dit combien de pièce il y a, **Width** jusqu'où elle s'étend sur les côtés."),
"Auto Pan": (
    "**Sync** locks it to the song: at 1/4 the sound goes to the other side and back once in every beat. On Free, **Rate** decides. Drag the eight points to shape the way.\n\n**Swing** makes the first half longer, **Offset** begins elsewhere, and **Retrigger** starts again with every new sound.",
    "**Sync** le cale sur le morceau : à 1/4 le son passe de l'autre côté et revient une fois par temps. Sur Free, c'est **Rate** qui décide. Glissez les huit points pour dessiner le chemin.\n\n**Swing** allonge la première moitié, **Offset** commence ailleurs, et **Retrigger** repart à chaque nouveau son."),
"Vibrato": (
    "Drag the points on the picture for **Depth** and **Rate**; with **Sync** the song decides the speed. **Drift** makes it uneven, as a hand or a worn tape.\n\n**Ramp** lets it come in slowly after each sound begins. **Stereo** at 90° moves left and right apart.",
    "Glissez les points de l'image pour **Depth** et **Rate** ; avec **Sync** c'est le morceau qui décide de la vitesse. **Drift** le rend irrégulier, comme une main ou une bande usée.\n\n**Ramp** le fait arriver doucement après chaque début de son. **Stereo** à 90° écarte la gauche et la droite."),
"Linear EQ": (
    "Drag a bell's **Band 1 Freq** and **Band 1 Gain** handles on the curve to place it, and double-click to flatten it; use **Low Cut** and **High Cut** for the brickwall ends. On the EQ tab choose **Band 1 Channel** among **Stereo**, **Mid** and **Side**, the **Kernel** size and **Tilt**; a larger kernel resolves more and delays more, as the header shows.",
    "Faites glisser les poignées **Band 1 Freq** et **Band 1 Gain** d'une cloche sur la courbe pour la placer, et double-cliquez pour l'aplatir ; utilisez **Low Cut** et **High Cut** pour les coupures en mur. Dans l'onglet EQ, choisissez **Band 1 Channel** parmi **Stereo**, **Mid** et **Side**, la taille **Kernel** et **Tilt** ; un noyau plus grand résout davantage et retarde davantage, comme l'indique l'en-tête.",
),
"Formant Filter": (
    "Take the ball from **A** to **U**, or choose a **Vowel**: the mouth says what you hear. **LFO** lets it talk by itself, at **Rate** or in time with **Sync**, and **Env** opens it with the strength of the sound. **Drift** makes the left and the right say different things, **Focus** makes the vowel clearer.",
    "Déplacez la bille de **A** à **U**, ou choisissez une **Vowel** : la bouche dit ce que vous entendez. **LFO** la fait parler toute seule, à la vitesse de **Rate** ou en rythme avec **Sync**, et **Env** l'ouvre avec la force du son. **Drift** fait dire autre chose à gauche et à droite, **Focus** rend la voyelle plus nette.",
),
"Envelope Shaper": (
    "Drag the **A** and **S** handles of each band on the picture to set its attack and its sustain, and move the **Low / Mid** and **Mid / High** lines to place the bands. **Look Ahead** lets the shape start before the sound arrives and **Ceiling** keeps the output under the top. **Low Attack**, **Mid Attack** and **High Attack** are the same settings in the grid.",
    "Faites glisser les poignées **A** et **S** de chaque bande sur le dessin pour régler l'attaque et le corps, et déplacez les lignes **Low / Mid** et **Mid / High** pour placer les bandes. **Look Ahead** fait commencer la forme avant l'arrivée du son et **Ceiling** garde la sortie sous le plafond. **Low Attack**, **Mid Attack** et **High Attack** sont les mêmes réglages dans la grille.",
),
"Loudness Rider": (
    "Set the **Target**, or drag its line beside the two bars, then turn up **Ride**: the fader moves by itself and the line shows where it has been. **Limit** is how far it may go, **Attack** and **Release** how quickly it goes down and comes back. **Ceiling** stops the peaks.",
    "Réglez **Target**, ou déplacez sa ligne à côté des deux barres, puis montez **Ride** : le fader bouge tout seul et la ligne montre où il est passé. **Limit** est la distance qu'il peut parcourir, **Attack** et **Release** la vitesse à laquelle il descend et revient. **Ceiling** arrête les crêtes.",
),
"Multiband Sat": (
    "Choose **Bands** and the five **Crossover** lines on the Mix tab, then open a band's tab to pick **Tape**, **Valve**, **Transformer** or **Clean** and set its drive, dynamics, tone and modulation. **Sync** keeps the modulation on the bar, or **Rate** sets it free; **Mix**, **Output** and **Auto Gain** finish the result. Drag the crossover lines on the picture to move them.",
    "Choisissez **Bands** et les cinq lignes **Crossover** dans l'onglet Mix, puis ouvrez l'onglet d'une bande pour choisir **Tape**, **Valve**, **Transformer** ou **Clean** et régler sa drive, sa dynamique, sa tonalité et sa modulation. **Sync** garde la modulation sur la mesure, ou **Rate** la libère ; **Mix**, **Output** et **Auto Gain** terminent le résultat. Faites glisser les lignes de croisement sur le dessin pour les déplacer.",
),
"Console Bus": (
    "**Drive** pushes the mix into the desk: the needles show how far it goes over the 0 that **Calibration** sets. Drag the dot on the curve, or turn **Weight**, for more iron in the lows. **Crosstalk** lets the left and the right touch, up to mono. **Hiss** is heard only while something plays.",
    "**Drive** pousse le mix dans la console : les aiguilles montrent de combien il dépasse le 0 fixé par **Calibration**. Déplacez le point sur la courbe, ou tournez **Weight**, pour plus de fer dans les graves. **Crosstalk** laisse la gauche et la droite se toucher, jusqu'au mono. **Hiss** ne s'entend que quand quelque chose joue.",
),
"Reel Tape": (
    "**Flux** pushes the tape, and **Auto Gain** keeps the loudness where it was. A slower **Speed** is darker and fuller. Drag the two dots on the curve for **Head Bump** in the lows and **Bias** in the highs. **Wow** and **Flutter** make the pitch waver, slowly and quickly; with **Sync** they follow the song.",
    "**Flux** pousse la bande, et **Auto Gain** garde le volume où il était. Une **Speed** plus lente est plus sombre et plus pleine. Déplacez les deux points sur la courbe pour **Head Bump** dans les graves et **Bias** dans les aigus. **Wow** et **Flutter** font onduler la hauteur, lentement et vite ; avec **Sync**, ils suivent le morceau.",
),
"Cassette": (
    "**Type I** is dark and full, **Type II** balanced, **Type IV** open: drag the dot on the curve from one to the next. **Drive** pushes the tape, **Warble** makes the pitch waver and **Azimuth** the highs come and go; with **Sync** both follow the song. **Dropout** makes it skip now and then.",
    "**Type I** est sombre et plein, **Type II** équilibré, **Type IV** ouvert : déplacez le point sur la courbe de l'un à l'autre. **Drive** pousse la bande, **Warble** fait onduler la hauteur et **Azimuth** fait aller et venir les aigus ; avec **Sync**, ils suivent le morceau. **Dropout** la fait manquer de temps en temps.",
),
"Vinyl": (
    "**Crackle** is the dust you see on the record, **Pop** its scratches, **Rumble** the motor. **Warp** bends the pitch once in every turn, or in time with **Sync**. Drag the dots on the curve: **RIAA** tilts the tone as a record does, **Mono Bass** puts everything below it in the middle.",
    "**Crackle** est la poussière que vous voyez sur le disque, **Pop** ses rayures, **Rumble** le moteur. **Warp** courbe la hauteur une fois par tour, ou en rythme avec **Sync**. Déplacez les points sur la courbe : **RIAA** incline le timbre comme un disque, **Mono Bass** met au centre tout ce qui est en dessous.",
),
"Cabinet": (
    "Choose the **Cabinet**, then drag the microphones in front of it: to the side for **Axis**, which is darker, away for **Distance**, which is airier. **Mic A** and **Mic B** are two kinds of microphone and **Blend** goes from one to the other; **Phase** turns the second against the first. **Room** adds the walls.",
    "Choisissez le **Cabinet**, puis déplacez les micros devant lui : sur le côté pour **Axis**, plus sombre, au loin pour **Distance**, plus aéré. **Mic A** et **Mic B** sont deux types de micro et **Blend** va de l'un à l'autre ; **Phase** tourne le second par rapport au premier. **Room** ajoute les murs.",
),
"Sub Harm": (
    "Put it on a bass or a kick. The light on the keyboard is the note it hears; turn up **Octave** and, if you like, **Twelfth**, and they light up below it. **Harmonics** makes the new bass heard on small speakers. **Track** is the highest note it follows, and **Ceiling** keeps it from going over.",
    "Mettez-le sur une basse ou une grosse caisse. La lumière sur le clavier est la note qu'il entend ; montez **Octave** et, si vous voulez, **Twelfth** : elles s'allument en dessous. **Harmonics** fait entendre la nouvelle basse sur de petites enceintes. **Track** est la note la plus haute qu'il suit, et **Ceiling** l'empêche d'aller au-delà.",
),
"Vintage Verb": (
    "**Space** chooses the place you see: a hall, a steel plate, a chamber or a nave. **Character** is its age, from the dark seventies to today. Drag the dot where the tail ends for **Decay**, and the one where it begins for **Pre-Delay**, which keeps the words clear. **Modulation** makes the tail move.",
    "**Space** choisit le lieu que vous voyez : une salle, une plaque d'acier, une chambre ou une nef. **Character** est son âge, des sombres années soixante-dix à aujourd'hui. Déplacez le point où finit la queue pour **Decay**, et celui où elle commence pour **Pre-Delay**, qui garde les mots clairs. **Modulation** fait bouger la queue.",
),
"Massive Space": (
    "Each light is an echo. **Sync** puts them on the beat; on Free, drag **Time**. **Density** melts them into a cloud, **Decay** is how long it lasts, **Warp** is the height of the wave they ride on and **Damp** makes them darker. **Freeze** holds what is there while the song plays.",
    "Chaque lumière est un écho. **Sync** les place sur le temps ; sur Free, déplacez **Time**. **Density** les fond en un nuage, **Decay** est sa durée, **Warp** la hauteur de la vague qui les porte et **Damp** les assombrit. **Freeze** retient ce qui est là pendant que le morceau joue.",
),
"Shimmer": (
    "Drag the first ray up or down for **Pitch**: +12 and +7 rise, −12 sinks. **Shimmer** is how much of the moved sound there is, **Feedback** how many times it moves again, and the other dot is **Decay**. **Size** and **Damping** are the room. **Freeze** holds it while the song plays.",
    "Déplacez le premier rayon vers le haut ou le bas pour **Pitch** : +12 et +7 montent, −12 descend. **Shimmer** est la quantité de son déplacé, **Feedback** le nombre de fois où il se déplace encore, et l'autre point est **Decay**. **Size** et **Damping** sont la pièce. **Freeze** le retient pendant que le morceau joue.",
),
"Spring": (
    "**Springs** chooses one, two or three coils and **Tension** stretches them, making the chirp longer and wilder. **Drip** brings the splash of the attack forward and **Damping** softens it. **Decay** sets how long the tank rings, while **Low Cut** and **High Cut** keep the lows and the top out of the spring. **Mix** and **Output** set how much tank you hear and how loud.",
    "**Springs** choisit un, deux ou trois ressorts et **Tension** les tend, ce qui allonge et exacerbe le piaillement. **Drip** avance le clapotis de l'attaque et **Damping** l'adoucit. **Decay** règle la durée de résonance de la cuve, tandis que **Low Cut** et **High Cut** gardent les graves et l'extrême aigu hors du ressort. **Mix** et **Output** règlent la part de cuve et le niveau.",
),
"Reverse Reverb": (
    "**Sync** makes the wave as long as a part of the bar; on Free, **Time** does. **Decay** is how steeply it grows, **Tone** and **Low Cut** its colour. Drag the dot for **Duck**: how much of the wave is left under the sound once it has arrived.",
    "**Sync** donne à la vague la durée d'une partie de la mesure ; sur Free, c'est **Time**. **Decay** est la raideur de la montée, **Tone** et **Low Cut** sa couleur. Déplacez le point pour **Duck** : ce qui reste de la vague sous le son une fois qu'il est arrivé.",
),
"Crystal Echo": (
    "Each crystal is an echo played backwards. Drag its tip for **Splice**, how long a piece is, and the second one up or down for **Pitch**: every echo is as much higher or lower than the last. **Recycle** sends them round again. **Sync** keeps them on the beat.",
    "Chaque cristal est un écho joué à l'envers. Déplacez sa pointe pour **Splice**, la longueur d'un morceau, et le deuxième vers le haut ou le bas pour **Pitch** : chaque écho est d'autant plus haut ou plus bas que le précédent. **Recycle** les renvoie. **Sync** les garde en rythme.",
),
"Grain Delay": (
    "The echo is a cloud: **Density** is how many grains it has, **Size** how long each is. Drag the dot for **Spray**, how far they are thrown, and **Jitter** makes them uneven. **Feedback** makes the next cloud, and **Diffuse** blurs it. The bright grains are the ones you hear now.",
    "L'écho est un nuage : **Density** est le nombre de grains, **Size** la longueur de chacun. Déplacez le point pour **Spray**, la distance à laquelle ils sont lancés, et **Jitter** les rend irréguliers. **Feedback** fait le nuage suivant, et **Diffuse** le floute. Les grains clairs sont ceux que vous entendez maintenant.",
),
"Tape Echo": (
    "**Heads** chooses which of the three heads play: each is further along the tape, so it answers later. The bars are the echoes; drag the second one for **Feedback**, and above 100% it begins to sing by itself. **Wow** and **Flutter** are the tape, **Spring** the spring behind it. **Sync** follows the song.",
    "**Heads** choisit lesquelles des trois têtes jouent : chacune est plus loin sur la bande, donc répond plus tard. Les barres sont les échos ; déplacez le deuxième pour **Feedback**, et au-dessus de 100 % il se met à chanter tout seul. **Wow** et **Flutter** sont la bande, **Spring** le ressort derrière. **Sync** suit le morceau.",
),
"BBD Delay": (
    "**Mode** sends the echoes to both sides or to and fro. Drag the second echo for **Feedback**. Turn **Tone** down and each is darker than the last. **Compander** keeps the noise of the echo down, and **Clock** adds the whine of an old pedal. **Sync** follows the song; on Free, drag **Time**.",
    "**Mode** envoie les échos des deux côtés ou d'un côté à l'autre. Déplacez le deuxième écho pour **Feedback**. Baissez **Tone** et chacun est plus sombre que le précédent. **Compander** réduit le bruit de l'écho, et **Clock** ajoute le sifflement d'une vieille pédale. **Sync** suit le morceau ; sur Free, déplacez **Time**.",
),
"Formant Shifter": (
    "Drag the dot to the side for **Pitch** and up or down for **Formant**: lower is a larger body, higher a smaller one. **Mode** Mono takes one voice, Stereo both sides, and Robot puts the same words on one note, an A that **Pitch** moves; **Mod** sways it, in time with **Sync**. It delays the track by 43 ms, and the song makes up for it.",
    "Déplacez le point sur le côté pour **Pitch** et vers le haut ou le bas pour **Formant** : plus bas, c'est un corps plus grand, plus haut un plus petit. En **Mode** Mono il prend une voix, Stereo les deux côtés, et Robot met les mêmes mots sur une seule note, un la que **Pitch** déplace ; **Mod** la fait osciller, en rythme avec **Sync**. Il retarde la piste de 43 ms, et le morceau compense tout seul.",
),
"Micro Width": (
    "Drag the dot outwards for **Width**: the middle stays where it is. **Algorithm** is how the sides are made, **Cents** how far they are out of tune, **Timing** how late. **Focus** leaves the bass in the middle. The colour is as bright as the sides really are.",
    "Déplacez le point vers l'extérieur pour **Width** : le centre reste où il est. **Algorithm** est la façon dont les côtés sont faits, **Cents** leur désaccord, **Timing** leur retard. **Focus** laisse les graves au centre. La couleur est aussi vive que les côtés le sont vraiment.",
),
"Sweep Filter": (
    "Drag the dot to the side for **Cutoff** and up for **Resonance**. **Sweep** is how far the filter walks from there, inside the coloured part, **Pattern** how, and **Sync** or **Rate** how quickly. **Env** opens it when you play harder. **Mode** chooses what passes, **Drive** makes it rougher.",
    "Déplacez le point sur le côté pour **Cutoff** et vers le haut pour **Resonance**. **Sweep** est la distance que parcourt le filtre à partir de là, dans la partie colorée, **Pattern** la manière, et **Sync** ou **Rate** la vitesse. **Env** l'ouvre quand vous jouez plus fort. **Mode** choisit ce qui passe, **Drive** le rend plus rugueux.",
),
"Ring Mod": (
    "Drag the line in the sound for **Freq**: low is a tremble, high is a bell. **Wave** goes from soft to sharp, **Stereo** moves the right away from the left. With **Pitch Follow** a note you play tunes it; with **Sidechain** another track takes its place. Keep some of the dry sound with **Mix**.",
    "Déplacez la ligne dans le son pour **Freq** : en bas c'est un tremblement, en haut une cloche. **Wave** va du doux au tranchant, **Stereo** éloigne la droite de la gauche. Avec **Pitch Follow**, une note que vous jouez l'accorde ; avec **Sidechain**, une autre piste prend sa place. Gardez un peu du son d'origine avec **Mix**.",
),
"Harmonizer": (
    "Click the key of the song on the keyboard, choose the **Scale**, and sing one note at a time: the light is your note and the arches go to the voices that answer. The **Voices** page chooses them, a third, a fifth, an octave; **Space** puts them left and right, **Time** a little later. It waits on the last note through the consonants.",
    "Cliquez la tonalité du morceau sur le clavier, choisissez **Scale** et chantez une note à la fois : la lumière est votre note et les arcs vont aux voix qui répondent. La page **Voices** les choisit, une tierce, une quinte, une octave ; **Space** les place à gauche et à droite, **Time** un peu plus tard. Sur les consonnes, il attend sur la dernière note.",
),
"Stutter": (
    "**Sync** is how long a slice is. **Style** is what becomes of it, and you see it: the same again, turned round, cut up, let through in blows, or brought to a stop like a tape. In **Trigger** Latch it goes on with the song; in MIDI it waits for a key. **Fade** softens the joints, **Spread** throws them to the sides.",
    "**Sync** est la durée d'une tranche. **Style** est ce qu'elle devient, et vous le voyez : la même encore, retournée, découpée, laissée passer par coups, ou arrêtée comme une bande. En **Trigger** Latch, il continue avec le morceau ; en MIDI, il attend une touche. **Fade** adoucit les raccords, **Spread** les lance sur les côtés.",
),
"Filter Bank": (
    "Drag the first dot for **Base** and **Resonance**, and the one at the top for **Spread**, how far apart the eight filters stand. Turn up **Seq** and they light up one after the other, at **Rate** or in time with **Sync**. **Type** is what each lets through, **Pan** sends them left and right.",
    "Déplacez le premier point pour **Base** et **Resonance**, et celui du haut pour **Spread**, l'écart entre les huit filtres. Montez **Seq** et ils s'allument l'un après l'autre, à la vitesse de **Rate** ou en rythme avec **Sync**. **Type** est ce que chacun laisse passer, **Pan** les envoie à gauche et à droite.",
),
"MidSide": (
    "Drag the dot on the right for **Mid Tilt**, the one on the left for **Side Tilt** and the one between for the **Pivot** they lean around. **Width** goes from mono to twice as broad, and **Bass Mono** keeps the lows in the middle. The shape beside it is as broad as your mix really is.",
    "Déplacez le point de droite pour **Mid Tilt**, celui de gauche pour **Side Tilt** et celui du milieu pour le **Pivot** autour duquel ils s'inclinent. **Width** va du mono au double de la largeur, et **Bass Mono** garde les graves au centre. La forme à côté est aussi large que votre mix l'est vraiment.",
),
"Phase Align": (
    "Put one microphone on the left and the other on the right. Drag the left one until the grey shape, both together, is at its largest and the needle goes to the green. **Invert** is for a microphone wired the other way round, **Phase** for what is left around **Phase Freq**.",
    "Mettez un micro à gauche et l'autre à droite. Déplacez celui de gauche jusqu'à ce que la forme grise, les deux ensemble, soit la plus grande et que l'aiguille aille dans le vert. **Invert** sert pour un micro câblé à l'envers, **Phase** pour ce qui reste autour de **Phase Freq**.",
),
"Sidechain Duck": (
    "Drag the eight points of the curve on the picture to shape the ducking, and set **Depth** for how far it drops. Choose **Sync** to repeat with the song or **Free**, where the **Trigger** is **Audio** above **Threshold** or **MIDI** with **Length**; **Low / Mid** and **Mid / High** place the bands and **Low**, **Mid** and **High** scale each one.",
    "Faites glisser les huit points de la courbe sur le dessin pour la dessiner et réglez **Depth** pour la profondeur de la baisse. Choisissez **Sync** pour répéter avec le morceau ou **Free**, où **Trigger** est **Audio** au-dessus de **Threshold** ou **MIDI** avec **Length** ; **Low / Mid** et **Mid / High** placent les bandes et **Low**, **Mid** et **High** dosent chacune d'elles.",
),
"Loudness Meter": (
    "Choose the preset of where the song will go, or set **Target**, and play the song from the beginning to the end. The large number is the whole of it: green is right, yellow is quiet, red is too loud. Keep **True peak** below −1 dB. **Tolerance** is how near is near enough.",
    "Choisissez le preset de l'endroit où ira le morceau, ou réglez **Target**, et jouez-le du début à la fin. Le grand nombre est le morceau entier : vert, c'est bon, jaune, c'est faible, rouge, c'est trop fort. Gardez **True peak** sous −1 dB. **Tolerance** est la marge admise.",
),
"Spectrum Lab": (
    "The filled line is the sound now, the other the highest it has been; the two strongest notes are named. Below it is what has passed, each colour over its own frequency, and beside it how broad the sound is. **Tilt** leans the picture, not the sound; **Kernel** makes it finer and slower. Clear forgets the highest.",
    "La ligne pleine est le son maintenant, l'autre le plus haut qu'il a atteint ; les deux notes les plus fortes sont nommées. En dessous, ce qui est passé, chaque couleur au-dessus de sa fréquence, et à côté la largeur du son. **Tilt** incline l'image, pas le son ; **Kernel** la rend plus fine et plus lente. Clear oublie le maximum.",
),
"Orchestral Perc": (
    "Press one of the six mallet instruments to put it under the upper keys: the light shows which one it is. On the **Keys** tab, **Keys** gives it the whole keyboard, and **Timpani** turns hits into rolls that last as long as the key is down. **Ring** shortens everything, **Tune** moves it, and **Space** is the hall.",
    "Appuyez sur l'un des six instruments à mailloches pour le placer sous les touches aiguës : la lumière indique lequel. Dans l'onglet **Keys**, **Keys** lui donne tout le clavier, et **Timpani** change les coups en roulements qui durent tant que la touche est tenue. **Ring** raccourcit tout, **Tune** le déplace, et **Space** est la salle.",
),
"Percussion": (
    "Press the things on the table: from left to right they have different sounds, and lower down you hit harder; beside the name are all the sounds of the one you struck last. The keys follow General MIDI, so a drum pattern plays at once. **Ring** shortens the strokes, **Punch** sharpens them, **Human** makes them less alike, and the **Mix** tab balances the nine groups.",
    "Appuyez sur les objets de la table : de gauche à droite ils ont des sons différents, et plus bas vous frappez plus fort ; à côté du nom se trouvent tous les sons du dernier frappé. Les touches suivent General MIDI, un rythme de batterie joue donc tout de suite. **Ring** raccourcit les coups, **Punch** les rend plus secs, **Human** les rend moins semblables, et l'onglet **Mix** équilibre les neuf groupes.",
),
"Brass": (
    "Choose **Solo Trumpet** and hold a chord; then raise **Vibrato** and shorten **Vibrato Delay** so the wobble arrives sooner. Switch to **Trumpet Section** or **Film Swell** for bigger sounds, shape the notes with **Swell** and **Scoop**, and loosen the section with **Human**.",
    "Choisis **Solo Trumpet** et tiens un accord ; puis monte **Vibrato** et raccourcis **Vibrato Delay** pour que le vibrato arrive plus tôt. Passe à **Trumpet Section** ou **Film Swell** pour des sons plus larges, sculpte les notes avec **Swell** et **Scoop**, et assouplis la section avec **Human**.",
),
"Reed": (
    "With **Tenor by the Window**, raise **Breath** to hear more air around the note, then raise **Scoop** to slide into it from below. For a rounder clarinet, pick **Chalumeau**; only the ways recorded for the instrument you chose appear beside its name.",
    "Pars de **Tenor by the Window** ; monte **Breath** pour plus d'air autour de la note, puis **Scoop** pour attaquer la note par le bas. Pour une clarinette plus ronde, prends **Chalumeau** ; à côté du nom, la fenêtre ne montre que les modes enregistrés pour l'instrument choisi.",
),
"World Winds": (
    "On the stage, click **Flute** and hold a note, then try the ways beside its name (**Long**, **Vibrato**, **Short**); only the recorded ones appear there. Turn **Breath** up to hear the air, **Space** to stretch the tail and **Vibrato** for a late wobble; set **Play** to **Legato** and **Glide** to 80 ms when you want one note to slide into the next.",
    "Pars de la scène : clique **Flute**, tiens une note et essaie les modes à côté du nom (**Long**, **Vibrato**, **Short**) ; seuls ceux qui sont enregistrés apparaissent là. Monte **Breath** pour entendre l'air, **Space** pour allonger la réverbération et **Vibrato** pour une ondulation qui arrive tard ; mets **Play** sur **Legato** et **Glide** à 80 ms quand tu veux qu'une note glisse dans la suivante.",
),
"World Plucks": (
    "Start on the stage: click **Concert Harp** and play an arpeggio, then let each note ring and die away. **Ring** sets how long each note rings, **Octave** adds a copy an octave up, **Echo** adds repeats and **Space** adds the room; the **FX** tab holds **Chorus**, **Tremolo** and **Room Size**.",
    "Pars de la scène : clique **Concert Harp** et joue un arpège, puis laisse chaque note résonner et s'éteindre. **Ring** règle la durée de résonance de chaque note, **Octave** ajoute une copie une octave au-dessus, **Echo** ajoute des répétitions et **Space** ajoute de la réverbération ; l'onglet **FX** contient **Chorus**, **Tremolo** et **Room Size**.",
),
"Choir": (
    "Hold a chord with **Evening Choir**: slide **Vowel** from 0 to 100 to move the mouths from Mm to Ee, or raise **Lips** so each note starts closed and opens over **Lips Time**. Raise **Singers** to thicken the choir, **Basses** and **Sopranos** for the octaves, and **Effort** to make it shine harder.",
    "Pars de **Evening Choir** et tiens un accord : fais glisser **Vowel** de 0 à 100 pour déplacer les bouches de Mm à Ee, ou monte **Lips** pour que chaque note parte bouche fermée et s'ouvre pendant **Lips Time**. Monte **Singers** pour un chœur plus fourni, **Basses** et **Sopranos** pour les octaves, et **Effort** pour faire briller davantage le chœur.",
),
"Bowed": (
    "Click **Solo Violin**, **Violins**, **Violas**, **Cellos** or **Double Bass** on the stage and hold a key; the ways recorded for it appear beside its name. Raise **Accent** for a sharper bow attack, **Slide** for a short rise into the note and **Vibrato** for the late wobble, then shape the hall with **Space**. In **Motion** you can set **Vibrato Rate** and **Vibrato Delay**.",
    "Sur la scène, clique **Solo Violin**, **Violins**, **Violas**, **Cellos** ou **Double Bass** et tiens une touche ; les modes enregistrés pour cet instrument apparaissent à côté de son nom. Monte **Accent** pour une attaque d'archet plus nette, **Slide** pour une légère montée vers la note et **Vibrato** pour l'ondulation qui arrive tard, puis règle la réverbération avec **Space**. Dans **Motion**, tu règles **Vibrato Rate** et **Vibrato Delay**.",
),
"Modular": (
    "Drag from a socket below to one above: a cable hangs between them, and light runs along it as strongly as it pulls. Pull a plug out and let go to take it away; the mouse wheel over a socket sets how strongly it pulls, as do the knobs of the **Cables** tab. Draw the eight bars for a pattern in time with the song. The red **Wave** socket carries the sound of the second oscillator itself: into a pitch it makes bells.",
    "Faites glisser d'une prise du bas vers une prise du haut : un câble pend entre les deux, et la lumière y court aussi fort qu'il tire. Retirez une fiche et lâchez-la pour l'enlever ; la molette au-dessus d'une prise règle sa force, comme les boutons de l'onglet **Cables**. Dessinez les huit barres pour un motif en rythme avec le morceau. La prise rouge **Wave** porte le son même du second oscillateur : dans une hauteur, elle fait des cloches.",
),
"Supersaw": (
    "Load **Festival Lead** and hold a chord: the seven saws beat against each other. Raise **Detune** for a wider, more nervous stack and lower **Sides** to tame the outer saws, then open **Cutoff** to make the chord brighter.",
    "Charge **Festival Lead** et tiens un accord : les sept scies battent les unes contre les autres. Monte **Detune** pour une nappe plus large et plus nerveuse, baisse **Sides** pour dompter les scies extérieures, puis ouvre **Cutoff** pour éclaircir l'accord.",
),
"Atmos": (
    "Load **First Morning** or **Chapel in the Rain**, then drag the sun up or down for **Light** and the four sliders for **Wind**, **Rain**, **Sea** and **Fire**. In **Sounds**, pick the bed timbre in **Bed of** and the choir in **Voices of**; **Flow** sets how fast the choir travels through its recording.",
    "Pars de **First Morning** ou de **Chapel in the Rain**, puis fais glisser le soleil de haut en bas pour **Light** et les quatre barres pour **Wind**, **Rain**, **Sea** et **Fire**. Dans **Sounds**, choisis le timbre du fond dans **Bed of** et le chœur dans **Voices of** ; **Flow** règle la vitesse à laquelle le chœur avance dans son enregistrement.",
),
"Pad Machine": (
    "Pick **First Light** and hold a chord, then drag the star across the sky: **Star Across** and **Star Up** are its two coordinates; each corner holds one of the three clouds, and the star crossfades between them. **Motion** sends the star travelling on a **Circle**, **Eight** or **Wander** path timed by **Turn**, while **Stars** adds short high glass notes and **Ensemble** detunes the three clouds a little against each other. Click a cloud's name to bring in the next of the sixteen sounds.",
    "Choisis **First Light** et tiens un accord, puis fais glisser l'étoile dans le ciel : **Star Across** et **Star Up** sont ses deux coordonnées ; chaque coin est l'un des trois nuages et l'étoile passe de l'un à l'autre en fondu. **Motion** envoie l'étoile en voyage sur un chemin **Circle**, **Eight** ou **Wander** dont **Turn** règle la durée, tandis que **Stars** ajoute de brèves notes aiguës de verre et **Ensemble** désaccorde un peu les trois sections entre elles. Clique sur le nom d'un nuage pour faire entrer le son suivant parmi les seize.",
),
"FM Lab": (
    "Play a slow chord on **Tine Piano**: the attack pings like a metal tine and then fades into a warm, round tail. Try another **Algorithm** to change how the six waves are linked, raise **Op 2 Level** for a harder attack and lower **Op 2 Ratio** to soften the metallic edge, and add **Feedback** for a rough growl.",
    "Ouvre **Tine Piano** et joue un accord lent : l'attaque scintille comme une lamelle de métal puis se prolonge en une traîne chaude et ronde. Essaie un autre **Algorithm** pour changer la façon dont les six ondes sont reliées, monte **Op 2 Level** pour une attaque plus dure et baisse **Op 2 Ratio** pour adoucir le tranchant métallique, tandis que **Feedback** ajoute un grondement rugueux.",
),
"Granular": (
    "Hold a chord and drag the handle over the landscape: sideways is the place in the sound that is read, upwards the grains get longer. **Density** is how many there are, **Spray** how far they jump, **Scan** lets the place walk by itself, and **Sparkle** adds grains an octave higher. Drop a sound of yours on the window to play with it; the project remembers where the file is.",
    "Tenez un accord et faites glisser la poignée sur le paysage : de côté, c'est l'endroit du son qui est lu ; vers le haut, les grains s'allongent. **Density** est leur nombre, **Spray** la distance de leurs sauts, **Scan** fait avancer l'endroit tout seul, et **Sparkle** ajoute des grains une octave plus haut. Déposez un son à vous sur la fenêtre pour jouer avec ; le projet retient où se trouve le fichier.",
),
"Additive": (
    "Try **Dawn Chorus** and hold a chord: it blends **Strings** and **Voice** while the upper waves breathe. Turn **Morph** to go from one spectrum to the other, then **Stretch** to pull the upper waves out of tune until the pad rings like a bell, and **Bloom** to let the highs arrive late. On the spectrum, drag the first sixteen beams to draw your own.",
    "Pars de **Dawn Chorus** et tiens un accord : il mêle **Strings** et **Voice** pendant que les partiels aigus respirent. Tourne **Morph** pour passer d'un spectre à l'autre, puis **Stretch** pour écarter les partiels jusqu'au métal de cloche et **Bloom** pour faire arriver les aigus plus tard. Sur le spectre, fais glisser les seize premiers rayons pour dessiner le tien.",
),
"Acid Bass": (
    "Start with **First Squelch** and hold a low key: the sixteen-step line starts by itself. Raise **Cutoff** to open the filter and **Resonance** to make it sing, then click the grid to draw notes and the rows below to add accents and slides.",
    "Pars de **First Squelch** et tiens une touche grave : la ligne de seize pas démarre toute seule. Monte **Cutoff** pour ouvrir le filtre et **Resonance** pour le faire chanter, puis clique dans la grille pour dessiner les notes et sur les rangées en dessous pour ajouter des accents et des glissements.",
),
}
