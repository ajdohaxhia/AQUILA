# ML Studio channel and mixer icons

The twelve stable instrument IDs and names are unchanged. Each asset is a 24-unit outline with one path, rendered through the existing native Canvas renderer using stroke width 1.7, round joins and round caps.

The five revised assets use established open-source artwork:

| ML Studio asset | Source | Licence |
| --- | --- | --- |
| Guitar | [Lucide guitar](https://github.com/lucide-icons/lucide/blob/bc3f40176b3c9a1a1a926652a1c4de414d8d6356/icons/guitar.svg) | ISC; see LUCIDE-LICENSE.txt |
| Bass | IconOven bass-guitar, official @iconoven/icons 1.0.1 Stroke package | MIT; see ICONOVEN-LICENSE.txt |
| Strings | IconOven violin, official @iconoven/icons 1.0.1 Stroke package | MIT; see ICONOVEN-LICENSE.txt |
| Keys | [Tabler Icons piano 3.31.0](https://github.com/tabler/tabler-icons/blob/v3.31.0/icons/outline/piano.svg) | MIT; see TABLER-LICENSE.txt |
| Effects | [Tabler Icons adjustments-horizontal 3.31.0](https://github.com/tabler/tabler-icons/blob/v3.31.0/icons/outline/adjustments-horizontal.svg) | MIT; see TABLER-LICENSE.txt |

[IconOven's official licence](https://iconoven.com/licence/icons) covers the Stroke style. No Pro artwork is used. Lucide and IconOven copyright and permission notices are retained in full beside these assets; Tabler's existing notice is copied here for completeness.

The source SVGs / selected official package records are retained in sources/. sources.json pins each original source URL, package revision and SHA-256, along with the normalized output hashes. Normalization uses tools/tabler-icons/gen.py: relative commands, arcs and circle/rectangle elements become absolute M/L/Q/C/Z commands combined into one path. The source geometry is otherwise unchanged; the wrapper applies ML Studio's existing stroke width.

Vocals, Drums, Kick, Snare, Hi-hat, Synth and Microphone remain the original ML Studio GPL-3.0-or-later artwork. Their SHA-256 values are recorded in sources.json to guard against unintended changes. No photos, AI-generated imagery, runtime downloads or personal profile data are included.
