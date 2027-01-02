# AQ Suite — fonti tecniche primarie

Ricerca fatta dal team il 01/01/2027. Le fonti servono per matematica e idee; il codice è originale AQUILA (GPL-3.0-or-later). Nessun codice o asset di terzi è stato copiato.

- **Filtri ZDF/TPT**: Andrew Simper, Cytomic — [Linear Trapezoidal State Variable Filter](https://cytomic.com/files/dsp/SvfLinearTrapezoidalSin.pdf), [SvfMatchingFeToTr](https://cytomic.com/files/dsp/SvfMatchingFeToTr.pdf), technical papers <https://www.cytomic.com/technical-papers>.
- **Modellazione fisica di corde e pianoforte**: Julius O. Smith III, CCRMA — [String Modeling](https://ccrma.stanford.edu/~jos/wiki/waveguide_synthesis/concepts/string-modeling.html), [Piano Synthesis (MUS420)](https://ccrma.stanford.edu/~jos/Piano/Piano_4up.pdf), [Virtual Electric Guitars with Faust](https://ccrma.stanford.edu/realsimple/faust_strings/faust_strings.pdf).
- **Percussioni e sintesi modale**: Travis Skare, CCRMA — [Efficient Real-Time Physical Modeling of Percussion Instruments](https://ccrma.stanford.edu/~travissk/travis_skare_thesis.pdf).
- **Ance e ottoni**: Stanford CCRMA — [Reed/bore models, STANM 91](http://ccrma.stanford.edu/files/papers/stanm91.pdf), [clarinet model STANM 73](https://ccrma.stanford.edu/STANM/stanms/stanm73/stanm73.pdf).
- **Coro e formanti**: KTH/Journal of Voice — [Choral ensemble singing / synthesizing choir](https://www.jvoice.org/content/ymvj-choral-ensemble-singing?SeriesKey=ymvj&startPage=0&KeywordRaw=Chorus).
- **Riverberi algoritmici e FDN**: CCRMA — [Artificial Reverberation](https://ccrma.stanford.edu/~jos/wiki/waveguide_synthesis/concepts/artificial-reverberation.html); DAFx 2020 — [Proceedings](https://dafx2020.mdw.ac.at/proceedings/DAFx2020Proceedings.pdf); Zenodo — [A Parametric Approach to Synthetic Impulse Response Generation](https://zenodo.org/records/22755684/files/A%20Parametric%20Approach%20to%20Synthetic%20Impulse%20Response%20Generation.pdf?download=1).
- **Loudness e true peak**: ITU-R BS.1770-5 (11/2023) — [Recommendation BS.1770](https://www.itu.int/dms_pubrec/itu-r/rec/bs/R-REC-BS.1770-5-202311-I!!PDF-C.pdf), include K-weighting, gating, true-peak oversampling. EBU R 128 per i target di produzione.
- **Oversampling / anti-aliasing**: letteratura sui filtri FIR polifase e sul ricampionamento (es. US 6,973,141 B1 come panoramica storica, non codice).
- **Isteresi magnetica/nastro**: Jiles–Atherton model, riassunto in [Developing Tools for the Recovery of Historical Audio Recordings](https://fenix.tecnico.ulisboa.pt/downloadFile/1970719973972521/Extended%20Abstract%20-%20Joao%20Barbosa.pdf).

Ogni plugin documenta nella propria intestazione le equazioni usate e i parametri; i test in `aq-dsp` e `aq-suite` misurano il comportamento reale.
