// Copyright (C) 2026 AQUILA contributors
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! What the plug-ins that come with the program are looked for by besides their names: what they do, in the languages
//! of the interface. The plug-in picker's search reads these words; nothing shows them.

const COMPRESSOR: &str = "compressor compression compressore compressione compresseur kompressor kompression compresor compresión compressão";
const REVERB: &str = "reverb reverberation room hall plate riverbero réverbération réverbe hall raum nachhall reverberación reverberação";
const DELAY: &str = "delay echo eco ritardo écho retard verzögerung retardo atraso";
const DISTORTION: &str = "distortion overdrive saturation drive distorsione saturazione distorsion verzerrer verzerrung sättigung distorsión saturación distorção saturação";
const PITCH: &str = "pitch intonazione tonalità hauteur tonhöhe tono afinación afinação";
const SYNTH: &str = "synth synthesizer sintetizzatore synthétiseur sintetizador";

const WORDS: &[(&str, &str)] = &[
    // Dynamics
    ("ML Pedals", "guitar amp amplifier cabinet cab pedalboard stompbox overdrive distortion fuzz tuner bass rig chitarra amplificatore cassa pedaliera pedali distorsore accordatore basso guitare ampli pédalier gitarre verstärker pedal guitarra amplificador"),
    ("ML Denoise", "noise suppressor reduction suppression denoiser remover hiss room fan air conditioner background hum clean ns1 togliere rumore soppressore fruscio ventola stanza sfondo pulire bruit souffle débruiteur rauschen entrauscher ruido supresor ruído supressor"),
    ("ML Gate", "noise gate expander ducker side chain sidechain porta rumore sibilo seuil bruit rauschen ruido puerta ruído"),
    ("ML Vocal Rider", "vocal rider gain rider leveler auto level leveling ride dynamics voce livello volume automatico nivelador"),
    ("ML Breath", "debreath de-breath breath remover inhalation mouth noise tamer respiro respiri souffle atem respiración"),
    ("ML Bus Comp", "glue vca mix bus drum bus master stereo side chain sidechain"),
    ("ML 11766", "fet limiting amplifier vocal"),
    ("ML LA2AA", "opto optical leveling vocal ottico"),
    ("ML Limiter", "limiter maximizer loudness ceiling gate limitatore limiteur limitador lautheit"),
    ("ML Press", "multiband maximizer multibanda multibande mehrband exciter eccitatore"),
    ("ML OTT", "upward multiband multibanda"),
    ("ML De-Esser", "deesser sibilance sibilanti sifflantes zischlaute sibilantes esse"),
    ("ML Soft Clipper", "clipper clip"),
    ("ML Transient Processor", "transient attack punch transienti attacco transitoires transienten transitorios ataque"),
    ("Spectral Duck", "ducker ducking side chain sidechain"),
    // Equalizers and filters
    ("ML EQ", "equalizer equaliser parametric dynamic equalizzatore parametrico égaliseur paramétrique entzerrer ecualizador equalizador"),
    ("ML Air", "air sheen exciter sparkle high shelf presence fresh maag brilliance warmth smooth aria brillantezza eccitatore brillance glanz brillo brilho"),
    ("ML Spacer", "side chain sidechain ducking masking spazio unmask"),
    ("ML Filter", "wah auto-wah autowah lowpass highpass filtro passa basso alto filtre"),
    ("Lemon Filter", "lowpass highpass filtro filtre"),
    ("ML Split", "crossover multiband bands bande bandes bänder bandas"),
    ("ML Low End", "sub subharmonic octave bass 808 kick exciter ottava bassi basso graves octave tiefbass subgraves octava"),
    // Space
    ("ML Reverb", "concert plate"),
    ("ML Hall", "large church cathedral"),
    ("ML Space", "convolution impulse response convoluzione impulso faltung convolution convolución"),
    ("ML Delay", "ping pong ping-pong tape"),
    ("ML Multiband Delay", "multiband"),
    ("ML Orbit", "8d binaural rotate headphones cuffie spatial"),
    ("ML Width", "stereo widener width imager mono compatible larghezza allargare breite largeur ancho largura"),
    // Modulation
    ("ML Chorus", "doubler ensemble coro raddoppio doublage"),
    ("ML Doubler", "vocal doubler adt microshift micro pitch spread wide stereo double raddoppio doppia voce doubleur doppler doblador dobrador"),
    ("Lemon Flanger", "flanging"),
    ("Lemon Phaser", "phasing"),
    ("ML Rotor", "rotary speaker rotating organ horn tremolo vibrato altoparlante rotante organo haut-parleur tournant orgue drehlautsprecher orgel altavoz giratorio"),
    ("ML Time Shaper", "stutter beat repeat glitch reverse gated shimmer granular tremolo ripetizione"),
    ("ML Vocoder", "robot talk voice voce"),
    ("Lemon Vocoder", "robot talk voice voce"),
    ("ML Riser", "build up buildup sweep noise salita"),
    ("ML Frequency Shift", "ring modulator shifter"),
    // Distortion
    ("ML Saturator", "warmth tube analog harmonics exciter waveshaper calore valvola armoniche röhre chaleur calor"),
    ("ML Fast Distortion", "fuzz"),
    ("ML Waveshaper", "wavefolder curve"),
    ("ML Tape", "analog warmth vintage lo-fi lofi nastro bande tonband cinta fita"),
    ("ML Amp", "guitar amplifier cabinet neural chitarra amplificatore ampli verstärker guitarra"),
    ("ML 12 Bit FX", "bitcrusher bit crusher lo-fi lofi sampler vintage"),
    // Pitch
    ("ML Vocal Tune", "autotune auto-tune tuning correction voice accordare correzione voce justesse stimmkorrektur"),
    ("ML Pitch Shift", "harmonizer formant octave armonizzatore ottava"),
    ("ML Tesla", "repair declip declipper denoise declick dehum noise restore editor riparare restauro rumore réparer reparieren"),
    // Tools
    ("ML Balance", "pan volume auto-pan autopan tremolo utility"),
    ("ML Gain", "volume trim utility guadagno verstärkung ganancia"),
    ("ML Phase", "polarity align alignment fase allineare polarità phase"),
    ("ML Stereo Enhancer", "widener width haas"),
    ("ML Stereo Shaper", "mid side matrix"),
    ("ML Meter", "loudness lufs true peak correlation level livello misuratore lautheit"),
    ("ML Reference", "compare a/b match confronto riferimento"),
    ("ML Patch", "rack modular chain macro catena"),
    ("ML Master Assistant", "mastering loudness"),
    ("ML Vocals", "channel strip voice voce canale voix stimme voz"),
    ("ML Guitars", "channel strip guitar chitarra canale guitare gitarre guitarra"),
    ("ML Drum Mix", "channel strip drums batteria canale batterie schlagzeug batería bateria"),
    ("Lemon Drop", "visualizer oscilloscope spectrum analyzer analizzatore oscilloscopio spettro"),
    ("ML Video Player", "movie film video"),
    // Instruments
    ("ML Analog", "analog analogue subtractive polysynth monosynth bass lead pad brass strings acid unison sync analogico basso ottoni archi analogique basse cuivres nappe cordes bläser streicher fläche analógico bajo metales colchón baixo metais"),
    ("ML Keys", "electric piano e-piano epiano tine reed clav keys keyboard soul funk jazz lo-fi lofi pianoforte elettrico tastiera tastiere lamelle ance piano électrique clavier claviers elektrisches klavier tasten piano eléctrico teclado teclados piano elétrico"),
    ("ML Organ", "tonewheel tone wheel drawbar drawbars rotary speaker gospel church theatre percussion scanner organo ruote foniche tiranti altoparlante rotante chiesa orgue électrique tirettes église roue phonique orgel zugriegel zahnradorgel kirche órgano eléctrico barras iglesia órgão"),
    ("ML Pluck", "plucked string guitar acoustic nylon steel twelve string bass double bass slap fretless harp lute koto banjo mandolin pizzicato physical modelling corde pizzicate chitarra basso contrabbasso arpa liuto mandolino modelli fisici cordes pincées guitare contrebasse harpe luth mandoline gezupft zupf saite gitarre kontrabass harfe laute cuerda pulsada guitarra bajo contrabajo laúd cordas dedilhadas violão harpa"),
    ("ML Mallet", "mallets marimba vibraphone vibes xylophone glockenspiel celesta thumb piano kalimba log drum tongue drum steel pan tubular bells chimes church bell music box singing bowl gong gamelan tuned percussion modal vibrafono xilofono campanelli campane campana carillon ciotola tibetana metallofono percussioni intonate bacchette vibraphone cloches cloche boîte à musique bol chantant percussions maillets vibraphon xylophon glocken spieluhr klangschale schlägel stabspiele vibráfono xilófono campanas campana caja de música cuenco tibetano sinos"),
    ("ML Drum Synth", "drum machine kick snare clap hat hi-hat cymbal cowbell tom rim shaker 808 909 electronic beat trap house techno batteria elettronica cassa rullante piatti charleston campanaccio boîte à rythmes grosse caisse caisse claire cymbale drumcomputer schlagzeug bassdrum becken caja de ritmos bombo caja platillo batería electrónica bateria eletrônica bumbo caixa prato"),
    ("ML Sampler", "sample campionatore campione échantillonneur sampler muestreador amostrador"),
    ("ML Chop", "slice sample campionatore taglia"),
    ("ML 12 Bit", "sampler vintage mpc campionatore"),
    ("ML Drums", "drum machine beat batteria boîte à rythmes schlagzeug batería bateria"),
    ("Lemon Drum Sampler", "drum machine pads batteria batterie schlagzeug batería bateria"),
    ("Lemon Slicer", "slice loop taglia"),
    ("Lemon SoundFont Player", "sf2 soundfont piano strings orchestra"),
    ("ML Pure Player", "sf2 soundfont piano strings orchestra pianoforte archi klavier streicher cuerdas cordas cordes"),
    ("ML Trio", "subtractive analog oscillator 3x osc"),
    ("ML Citrus", "fm frequency modulation"),
    ("ML Wave", "wavetable bass lead"),
    ("ML Plasma", "wavetable granular sfz"),
    ("ML Ambient", "pad drone ambiente"),
    ("Smith", "additive additiva"),
    // AQ-SUITE-BEGIN
    ("AQ Grand Piano", "grand piano aq pianoforte coda concert felt martello hammer pedale pedal strings corde keys tasti a seen from inside every string can be played the makes it intimate and lid opens or closes sound"),
    ("AQ Studio Drums", "studio drums aq batteria kick cassa snare rullante tom hihat charleston crash ride overhead room acoustic acustica percussioni three recorded drum kits for the stage and club with close microphones from a whisper to full force"),
    ("AQ Electric Bass", "electric bass aq basso elettrico finger dita pick plettro slap di amp pickup mute slide groove an to play on its own neck with fingers or a move palm that mutes and clean amplified sound"),
    ("AQ Strings", "strings aq archi violins violini viola violas cello violoncelli bass contrabbassi orchestra orchestral legato pizzicato spiccato tremolo cellos and double basses together or one desk at a time long tied plucked bouncing trembling from chamber group to symphony"),
    ("AQ Workstation", "workstation aq rompler layer split multi keys bell pluck pad brass strings choir lead ethnic trap hiphop pop rnb lofi cinematic four instruments at once each with its family level place and octave bells pads choirs basses leads on top of other or over the keyboard"),
    ("AQ Mello", "mello aq mellotron tape nastri flute flauto strings archi choir coro brass ottoni cello organ organo wow flutter drift vintage a keyboard whose every key runs three tapes at once of or that sway hiss and end after eight seconds"),
    ("AQ Wavetable", "wavetable aq synth synthétiseur morph unison zdf filter lfo mseg matrix edm electronic pad lead bass two landscapes of waves to walk through pads basses and leads whose timbre moves while they sound with filters an envelope your choice a slow wave move them"),
    ("AQ Poly Analog", "poly analog aq analogue synth ladder ota svf chorus warm pad lead bass vintage a synthesizer with the warmth of old circuits for chords basses and leads two waves three kinds filter envelopes to draw by hand notes that drift apart little"),
    ("AQ Club Synth", "club synth aq edm pop trap house supersaw brass lead pluck arp arpeggiator dance electronic five neon sounds to stack and sub with a filter an rhythmic gate made for the floor"),
    ("AQ Sub Bass", "sub bass aq 808 mono low end basso subgrave trap hiphop drill glide drive deep basses and 808s one note at a time draw how long the rings far its pitch falls watch loudspeaker move"),
    ("AQ Lo-Fi Keys", "lo-fi keys aq lofi rhodes electric piano toy music box carillon vinyl wobble crush dusty chill hiphop an a and worn tape with dust coarse samples warmth chords for rainy evening"),
    ("AQ Chord Synth", "chord synth aq chords accordi progression progressioni inversioni strum scale scala pop house rnb ambient one finger a whole choose the key on circle of fifths and kind then it spread or let play in rhythm"),
    ("AQ Resonator", "resonator aq risonatore comb modal midi pitch tuning decay damping resonances risonanze bank of tunable and resonators that track notes chords with stereo spread wet dry blend"),
    ("AQ Dynamic EQ", "dynamic eq aq equalizzatore dinamico compressor multiband sidechain m s mid side spectrum eight-band equalizer with zero-latency or linear-phase operation processing and a real-time analyzer"),
    ("AQ Resonance", "resonance aq risonanza spectral soppressore suppress fft harsh sibilance room delta adaptive suppressor using a dynamic with selectivity sharpness monitoring mid side and automatic or manual modes"),
    ("AQ Multiband Comp", "multiband comp aq compressor multibanda compressore expander dynamics mix bus mastering four-to-six-band with linkable bands solo look-ahead sidechain input and automatic makeup for balanced mixes"),
    ("AQ Maximizer", "maximizer aq limiter mastering true peak lufs loudness ceiling brickwall true-peak with oversampled detection transparent punch dynamic and crisp modes irc-style release integrated readout"),
    ("AQ Analog Drive", "analog drive aq saturator saturazione valve retro tape console preamp transformer distortion warmth growl five-model and with punish stage tilt cut parallel mix"),
    ("AQ Multi Echo", "multi echo aq delay ritardo tape analog digital slap dub pingpong groove swing diffusion multi-style machine with and ping-pong modes saturation for rich rhythmic echoes"),
    ("AQ Lo-Fi Box", "lo-fi box aq lofi texture vinyl noise wobble distort crush bit space wear vintage dusty all-in-one unit combining and distortion magnetic global magnitude with tone curves"),
    ("AQ Upright", "upright aq vertical piano pianoforte parlor felt detuned room warm honky tonk tack keys verticale sordina an in a real three strings key that are never quite tune with each other hammers from to tacks the strip of practice pedal and noises action"),
    ("AQ Electric Piano", "electric piano aq epiano tine reed clav tremolo phaser amp soul funk jazz neo pianoforte elettrico ance lamelle tines reeds and struck strings built from their own physics move the pickup to make them bark then send through chorus an amplifier"),
    ("AQ Toy Keys", "toy keys aq celesta music box vibraphone glockenspiel bell bells carillon giocattolo vibrafono campane mallet six small instruments with a you can move piano its motor and"),
    ("AQ Acoustic Bass", "acoustic bass aq double contrabbasso upright pizzicato bowed arco jazz folk basso acustico slide a plucked or and an guitar with growl fingers on the board slides one-string legato"),
    ("AQ Acoustic Guitar", "acoustic guitar aq chitarra acustica nylon steel twelve string fingerstyle strum arpeggio picking folk chord accordi capo and strings one key can hold a whole hand strums or picks it in time with the song nine rhythms"),
    ("AQ Electric Guitar", "electric guitar aq chitarra elettrica clean crunch lead rock funk metal power chord single coil humbucker palm mute harmonics pinch slide amp an and its amplifier from to one key can hold a whole or the hand plays it in time with song mutes makes ring"),
    ("AQ Orchestral Perc", "orchestral perc aq percussion timpani bass drum snare cymbals gong triangle glockenspiel xylophone marimba vibraphone tubular bells balafon mallets film trailer percussioni orchestra campane tubolari xilofono vibrafono percussions d'orchestre timbales cloches and small metals under the lower keys upper ones a or all recorded"),
    ("AQ Percussion", "percussion aq hand drums conga bongo cajon darbuka frame drum tambourine shaker cabasa guiro claves woodblock cowbell agogo triangle claps percussioni a mano tamburello legni campanacci percussions tambourin cloches groove latin afro congas bongos darbukas wood bells and shakers on one table every stroke recorded for grooves beside or instead of kit"),
    ("AQ Brass", "brass aq ottoni tromba trombone corno tuba fiati fanfara sezione trumpet french horn ensemble section fanfare cuivres trompette cor harmonie funk stabs muted film swell scoop sordina sourdine crescendo souffle vibrato four real instruments and recorded note by playable alone or as a of up to for fanfares hits swells"),
    ("AQ Reed", "reed aq ance clarinetto oboe fagotto sassofono tenore saxello legni jazz klezmer clarinet bassoon saxophone tenor reeds anche clarinette hautbois basson ténor souffle growl scoop breath sax fiato vibrato anches glissando five real and recorded note by with for smoky film tunes"),
    ("AQ World Winds", "world winds aq flute recorder ocarina harmonica didgeridoo breath vibrato fiati flauto dolce armonica soffio respiro venti fl te bec souffle vent digéridou scoop fall swell drone flauti armoniche tes glissando chute ten wind instruments recorded note by from to where the slide and are part of performance"),
    ("AQ World Plucks", "world plucks aq plucked harp harpes kalimba mbira nyunga dan tranh psaltery strumstick ring octave echo space tremolo arpa salterio risonanza eco spazio psaltérion résonance écho espace arpège pincé lamelles ottava harps a and five thumb pianos all recorded note by on after you let go of the key until they fade"),
    ("AQ Choir", "choir aq vocal chorus vowel ah oo ee singers voices breath vibrato throat effort coro voce cantanti respiro gola ch ur chorale voyelle voix chanteurs souffle gorge bocca labbra sforzo bouche lèvres a that follows your hand opening its mouths from closed hum through and to with up five groups of overlapping"),
    ("AQ Bowed", "bowed aq strings violin violins violas cellos double bass arco pizzicato tremolo spiccato slide accent archi violino viole violoncelli contrabbasso archet cordes violon altos violoncelles contrebasse legato viola vibrato a lone whole string sections and recorded note by playable in four or five ways depending on the instrument straight trembling bouncing plucked"),
    ("AQ Modular", "modular aq rack cable patch oscillator filter folder wavefolder fm ring modulation sequencer steps lfo envelope random modulare cavi sintetizzatore passi casuale modulaire c bles séquenceur pas a with two oscillators noise and cables you draw from envelopes waves dice to whatever they should move for sounds built by hand"),
    ("AQ Supersaw", "supersaw aq sawtooth saw trance lead chord pluck gate detune sides resonance cutoff filter house drop synth sega scordata accordo largo filtro risonante scie désaccordée nappe dents large brillant résonance filtre seven waves slightly out of tune doubled at a selectable interval and pushed through resonant for leads wide chords plucked drops"),
    ("AQ Atmos", "atmos aq atmosfera paesaggio ambient colonna sonora notte pioggia mare fuoco vento coro weather landscape atmosphere soundscape paysage pluie mer feu vent ch ur météo rain wind sea fire choir sole nuit grillons a sounding in three layers tuned bed real rebuilt from small grains and made of for scenes long film textures"),
    ("AQ Pad Machine", "pad machine aq clouds star sky ambient ensemble strings glass bells organ flutes choir stella cielo coro vetro campane nuages étoile ciel ambiance nappe cordes ch ur archi organo fiati cloches verre three of sound in the corners a and between them drag it to blend timbres at equal loudness or let travel on its own over held chord"),
    ("AQ FM Lab", "fm lab aq synthesis sine operator ratio level feedback algorithm electric piano bell bass tine metal basso algoritmo basse électrique synthèse sinusoïdale opérateur cloche sintesi operatore pianoforte elettrico campana metallo pianos glass bells round basses and struck all come from six waves that shake each other in sixteen ways"),
    ("AQ Granular", "granular aq grains cloud texture freeze stretch sample drop pad ambient glitch scan reverse granulare grani nuvola tappeto nuage nappe étirer geler échantillon takes a sound apart into and plays it as choir note of recorded instrument or any file you on the window for pads rain notes sounds nobody else has"),
    ("AQ Additive", "additive aq partials sine waves spectrum draw harmonics bell pad morph stretch bloom shimmer onde timbro parziali sinusoidali spettro armoniche campana metallo additif partiels spectre harmoniques cloche nappe métal dessin up to 128 pure make every note so two timbres can melt into each other metal or be drawn by hand on the"),
    ("AQ Acid Bass", "acid bass aq line squelch slide accent resonance diode ladder filter basso linea accento risonanza filtro basse glissando grésillement techno electro acido diodi sequenza passi acide filtre grille ligne séquenceur a squelchy mono with that rings and screams plus sixteen-step of notes accents slides for"),
    ("AQ Linear EQ", "linear eq aq phase mastering bell tilt low cut high mid side kernel equalizzatore fase lineare campane taglio a equaliser that changes the tone without moving anything in time it delays track little and song makes up for"),
    ("AQ Tilt EQ", "tilt eq aq baxandall mastering tone balance bright dark sub air leans the whole sound towards or around one point like a seesaw two anchors hold very low and high"),
    ("AQ Tube Program EQ", "tube program eq aq passive equalizzatore valvolare low boost cut high air transformer warm an equaliser for whole mixes in the old way it raises and cuts same notes at once full clean together opens top softly"),
    ("AQ Console EQ", "console eq aq channel equalizzatore canale proportional q hp lp desk the four-band equaliser of a mixing small moves are wide and gentle large ones narrow firm"),
    ("AQ Graphic 31", "graphic 31 aq eq band equalizzatore grafico iso octave constant q foh thirty-one sliders a third of an each that you draw in one stroke the mouse"),
    ("AQ Formant Filter", "formant filter aq vowel talk wah vocal formanti vocali parlato filtro bocca makes any sound say a e i o u move the mouth by hand or let it in time with song"),
    ("AQ Tube Comp", "tube comp aq valve compressor mastering soft optical glue bus a for the end of mix louder it gets firmer holds"),
    ("AQ Diode Comp", "diode comp aq compressor bus punchy 1176 fet ratio snap a fast that grips and adds an edge for drums guitars"),
    ("AQ Expander", "expander aq gate downward upward dynamics hysteresis sidechain makes quiet parts quieter or loud ones louder it cleans the space between words and gives drums their punch back"),
    ("AQ Glue VCA", "glue vca aq bus compressor mix mastering parallel sidechain the that holds a together gentle firm and with steps instead of guesses"),
    ("AQ Clip Pro", "clip pro aq clipper limiter oversampling hard soft cubic fold delta low high takes the tips off peaks without any pumping so that rest can be louder"),
    ("AQ Envelope Shaper", "envelope shaper aq transient attack sustain three band look ahead ceiling transitori attacco corpo tre bande anticipo more or less body separately for lows mids and highs drums that must hit harder ring"),
    ("AQ Loudness Rider", "loudness rider aq leveling fader target lufs rms automation mix bus podcast livello bersaglio a hand on the it keeps voice or at you choose slowly without squashing"),
    ("AQ Multiband Sat", "multiband sat aq saturation tape valve transformer clean drive crossover sync modulation saturazione multibanda nastro valvola warmth where you want it four to six bands each with its own kind of so the lows can growl while highs stay"),
    ("AQ Preamp", "preamp aq mic line valve class a transformer fet gain pad phase four microphone preamps in one and"),
    ("AQ Console Bus", "console bus aq summing analog color transformer crosstalk saturation hiss calibration mixer somma calore trasformatori diafonia saturazione fruscio what happens to a mix that goes through big old desk little weight below rounder peaks and channels touch"),
    ("AQ Reel Tape", "reel tape aq magnetic saturation warm wow flutter hiss bias flux head bump mastering nastro magnetico saturazione calore sbobinatura fruscio a of studio fuller lows softer highs rounded peaks and pitch that is never quite still"),
    ("AQ Cassette", "cassette aq compact tape type i ii iv warm lofi hiss warble azimuth dropout cassetta nastro saturazione fruscio ondeggiamento a in small player darker wobbly with gaps and if you ask for them nothing hisses while plays"),
    ("AQ Vinyl", "vinyl aq record turntable dust crackle pop warp wow riaa mono bass rumble lofi giradischi vinile polvere crepitio fruscio ronzio a on crackles slow wobble and the in middle surface is heard only while something plays"),
    ("AQ Tube Warmth", "tube warmth aq triode valve saturator harmonics bias sag analog two valves that add the of old recordings from a breath to growl"),
    ("AQ Bitcrush Pro", "bitcrush pro aq bit crusher reduction lo-fi vintage 12 sample rate dither jitter early samplers game consoles and broken radios fewer bits samples"),
    ("AQ Cabinet", "cabinet aq guitar bass speaker impulse response mic room microphone phase distance axis cab cassa chitarra basso microfono stanza cono the box and two microphones for a or recorded straight into interface move with mouse"),
    ("AQ Sub Harm", "sub harm aq octave twelfth harmonics small speaker kick 808 bass subarmoniche ottava dodicesima armoniche cassa follows a and adds an below it that make heard on phone too"),
    ("AQ Vintage Verb", "vintage verb aq reverb hall plate chamber sanctuary 70s 80s modern decay predelay modulation riverbero sala piastra camera santuario halls plates and rooms with the colour of three ages from warm dark to open clear"),
    ("AQ Massive Space", "massive space aq echo delay cosmic wash dense warp freeze stereo tail eco ritardo cosmico nuvola densita gelo echoes that melt into an enormous cloud leaves it hanging there while the song plays"),
    ("AQ Shimmer", "shimmer aq reverb octave pitch shift freeze damp pad riverbero ottava trasposizione coda luccichio a whose tail rises like choir fifth or an above the sound sinks below it"),
    ("AQ Plate", "plate aq reverb piastra dense smooth vocal snare ambient a sheet of steel that rings the countless voices and snares"),
    ("AQ Room Verb", "room verb aq reverb stanza chamber early late natural depth stereo a real from closet to hall that you feel more than hear"),
    ("AQ Spring", "spring aq reverb molla tank guitar amp surf drip chirp dispersion riverbero sorgente chitarra amplificatore the springs of a amplifier splash on attack and short metal ring after it"),
    ("AQ Reverse Reverb", "reverse reverb aq swell tempo sync pre delay ducking inverso riverbero rigonfiamento attacco a that grows before the word or hit and stops when it arrives has to hear ahead so delays track song makes up for"),
    ("AQ Crystal Echo", "crystal echo aq reverse backwards slices granular cloud tape riciclo eco rovescio fette granulare nuvola nastro echoes cut into and played higher or lower until they fade"),
    ("AQ Grain Delay", "grain delay aq granular grains cloud jitter spray diffuse feedback eco granulare grani nuvola diffusione an echo that comes back as a of tiny pieces instead copy"),
    ("AQ Tape Echo", "tape echo aq heads wow flutter spring limiter feedback nastro testine molla limitatore an machine with three on a loop of and behind it"),
    ("AQ BBD Delay", "bbd delay aq bucket brigade analog dark compander clock ping pong secchielli analogico companding rumore the soft echo of an pedal darker every time it comes back"),
    ("AQ Formant Shifter", "formant shifter aq pitch vocal voice robot harmony transpose formanti intonazione voce trasposizione moves the of a and size who sings each on its own deeper younger or"),
    ("AQ Micro Width", "micro width aq widener stereo detune chorus slap focus mono allargatore ampiezza centro opens a sound to the sides and leaves its middle where it was in nothing goes missing"),
    ("AQ Sweep Filter", "sweep filter aq resonant wah envelope follower lfo steps drive analog filtro risonante spazzata inviluppo passo a that opens and closes in time with the song or how hard you play"),
    ("AQ Auto Pan", "auto pan aq autopan stereo rhythmic groove swing lfo moves a sound from side to at its own speed or with the song along curve that you draw"),
    ("AQ Ring Mod", "ring mod aq modulation carrier sidechain midi pitch follow waveform morph stereo bell metallic anello modulazione portante campana metallico turns a sound into bells metal or buzz by multiplying it with another one"),
    ("AQ Vibrato", "vibrato aq pitch modulation sync drift stereo quadrature that goes up and down nothing else tape strings or a worried radio"),
    ("AQ Tremolo", "tremolo aq optical valve chop amplitude modulation sync quadrature stereo trémolo sine triangle and hard-chop with tempo"),
    ("AQ Harmonizer", "harmonizer aq harmony vocal diatonic key scale voices coro armonia voci diatonico tonalita sings along with you up to four that stay in the of song"),
    ("AQ Stutter", "stutter aq beat repeat glitch reverse gate tape stop slice ritmo ripetizione rovescio fetta repeats reverses chops or stops a of the sound always in time"),
    ("AQ Filter Bank", "filter bank aq resonant bands sequence steps pan formant comb parallel serial banco filtri risonanti bande sequenza passi eight narrow filters that light up together or one after the other like a melody made of tone"),
    ("AQ MidSide", "midside aq mid side m s matrix tilt eq stereo width bass mono crossover balance centro lati matrice inclinazione larghezza brightens or darkens the middle and sides of a mix separately makes it wider narrower"),
    ("AQ Phase Align", "phase align aq alignment polarity delay allpass correlation mic drums fase allineamento polarita ritardo correlazione microfoni two microphones on the same thing one left and right it lines them up so that they add instead of cancelling"),
    ("AQ Sidechain Duck", "sidechain duck aq ducking pump kick sync midi curve crossover bassi medi alti pompa makes a sound step aside on every beat with you draw no to connect unless want one"),
    ("AQ Loudness Meter", "loudness meter aq lufs true peak lra plr ebu r128 bs1770 momentary short term integrated misuratore picco tells you how loud your song is with the numbers that streaming services and radio stations look at it changes nothing"),
    ("AQ Spectrum Lab", "spectrum lab aq analyzer fft cqt peak hold tilt waterfall cascade goniometer correlation spettro analizzatore picco cascata goniometro shows what a sound is made of while it plays the notes highs how wide changes nothing"),
    ("AQ HalfTime", "halftime aq half time slow mezzo tempo metà velocità lento rallenta trap drag reverse swell demi vitesse ralenti plays one track at speed or slower while the song goes on in loops of beat to eight bars that catch up with and lows highs stay"),
    ("AQ Beat Shaper", "beat shaper aq time volume envelope draw stutter scratch tape stop gate glitch trance duck sidechain disegna tempo inviluppo how and move through one to four bars stutters scratches stops gates ducking locked the song in thirty-six slots that midi notes can play"),
    ("AQ Better 1 or 2", "better 1 or 2 aq assistant ear choose compare versions ab taste learn mix easy beginner tone brightness warm punch distance dirt equalizer compressor reverb saturation plays a track in two equally loud and asks which one is after dozen answers it sounds the way you like"),
    // AQ-SUITE-END
];

/// The families that whole groups of them belong to.
const FAMILIES: &[(&str, &[&str])] = &[
    (COMPRESSOR, &["ML Bus Comp", "ML 11766", "ML LA2AA", "ML Limiter", "ML Press", "ML OTT", "ML Vocal Rider", "ML Vocals", "ML Guitars", "ML Drum Mix"]),
    (REVERB, &["ML Reverb", "ML Hall", "ML Space", "ML Time Shaper"]),
    (DELAY, &["ML Delay", "ML Multiband Delay", "ML Time Shaper"]),
    (DISTORTION, &["ML Saturator", "ML Fast Distortion", "ML Waveshaper", "ML Tape", "ML Amp", "ML 12 Bit FX", "ML Soft Clipper"]),
    (PITCH, &["ML Vocal Tune", "ML Pitch Shift", "ML Frequency Shift"]),
    (SYNTH, &["ML Analog", "ML Drum Synth", "ML Trio", "ML Citrus", "ML Wave", "ML Plasma", "ML Ambient", "Smith"]),
];

/// The words of the plug-in `name`, with spaces between them.
pub(crate) fn of(name: &str) -> String {
    let own = WORDS.iter().filter(|(n, _)| *n == name).map(|(_, words)| *words);
    own.chain(FAMILIES.iter().filter(|(_, names)| names.contains(&name)).map(|(words, _)| *words)).collect::<Vec<_>>().join(" ")
}

/// The words that a plug-in of the lists is found by, besides what the lists say of it.
pub(crate) fn known(entry: &crate::plugin_db::Entry) -> String {
    if entry.builtin { return of(&entry.name); }
    crate::plugins::included::of(&entry.uid).map(|pack| format!("{} {}", pack.name, pack.about)).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use crate::app::App;

    /// Every effect of the program is found by what it does, and no word names one that is not there.
    #[test]
    fn the_stock_plug_ins_are_found_by_what_they_do() {
        let mut app = App::new(None);
        app.plugins = crate::plugins::Plugins::builtins();
        app.state.plugdb.rebuild(&app.state.session.plugins);
        let lists = &app.state.plugdb.lists;
        let names: Vec<_> = lists.fx.iter().chain(&lists.gens).filter(|e| e.builtin).map(|e| e.name.as_str()).collect();
        for (name, _) in super::WORDS {
            // Some are shown only where they work.
            assert!(names.contains(name) || ["ML Master Assistant", "ML Patch", "ML Video Player", "ML Ambient", "Smith", "ML Plasma"].contains(name), "{name} of {names:?}");
        }
        let unnamed: Vec<_> = lists.fx.iter().filter(|e| e.builtin && super::of(&e.name).is_empty()).map(|e| &e.name).collect();
        let technical = ["Lemon Peak Controller", "Lemon Formula Controller", "ML Audio Visualizer", "AudioVisualizer", "TIME-12"];
        assert!(unnamed.iter().all(|name| technical.contains(&name.as_str())), "{unnamed:?}");
        for (query, wanted) in [
            ("compressor", "ML Bus Comp"), ("compressore", "ML LA2AA"), ("noise gate", "ML Gate"), ("noise suppressor", "ML Denoise"), ("togliere rumore", "ML Denoise"), ("fruscio", "ML Denoise"), ("guitar amp", "ML Pedals"), ("pedaliera", "ML Pedals"), ("accordatore", "ML Pedals"), ("tremolo", "ML Rotor"), ("riverbero", "ML Hall"),
            ("eco", "ML Delay"), ("distorsione", "ML Saturator"), ("sub", "ML Low End"), ("autotune", "ML Vocal Tune"), ("sibilanti", "ML De-Esser"),
            ("declipper", "ML Tesla"), ("égaliseur", "ML EQ"), ("stereo", "ML Width"),
        ] {
            app.state.plugin_picker.query.set(query);
            let found = crate::plugin_picker::found(&app.state, true);
            assert!(found.iter().any(|name| name == wanted), "{query}: {found:?}");
        }
        // A name typed is the first choice, for Enter.
        for name in ["ML Width", "ML Gate", "ML Delay", "ML Filter"] {
            app.state.plugin_picker.query.set(name);
            assert_eq!(crate::plugin_picker::found(&app.state, true)[0], name);
        }
    }
}
