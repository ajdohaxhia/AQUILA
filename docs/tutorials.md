<!-- The tutorials inside AQUILA. How a line is read: crates/os-app/src/help/tour.rs. The three languages have the same steps and the same {names}. -->

## Start here

### first-beat | Make your first beat | 5
- win:playlist > channels :: A new song asks how to begin. Choose {Drums}, and a track with a drum kit appears. No cards? Click {New track} first.
- win:rack :: Here are a kick, a snare and a hat. Each row is a sound, each square a moment. Sixteen squares are one bar.
- key:rack-steps > notes :: Switch on the first square of Kick. Four squares are one count.
- key:rack-step-1-5|key:rack-steps > notes 3 :: Now squares 5, 9 and 13 in the same row: a kick on every count.
- key:transport > plays :: Press Play, or the space bar. The beat goes round while you change it.
- key:rack-step-2-5|key:rack-steps > notes 4 :: Put Snare on 5 and 13, then Hat on every other square. Nothing can break: Ctrl+Z takes back each step.
- key:transport > stops :: The space bar stops it. That is a beat, and it is yours.

### first-song | Turn a beat into a song | 5
- win:playlist :: This is the whole song, from left to right. Each line is a track, and each block plays what is in it.
- win:playlist > clips :: Click a block and press Ctrl+B: there is another one after it. Blocks can be dragged, and made longer at their edge.
- hint:New track > channels :: Click {New track} and choose {Instrument}. A bass or a piano goes well with a beat.
- key:piano-notes|win:piano > notes 4 :: Its notes are written here. Click a few in the grid, then press the space bar to hear them with the beat.
- win:playlist > edits :: Drag the new block further to the right, so that it comes in later. A song lives on what comes and goes.
- menu:file :: Open {File} and choose {Save}. Save often.

### find | Find anything in AQUILA | 2
- hint:Search functions (Ctrl+Shift+F) :: You never have to remember where a thing is. Click the magnifier, or press Ctrl+Shift+F, and write what you want to do.
- - :: Words work in English and in your language, in any order: reverb, split, metronome. Enter does it at once.
- key:browser|win:browser :: Here at the side are your sounds, the instruments and the effects. Search at the top, then drag what you like into the song.
- menu:help :: Rest the pointer on a control and it says what it does. The whole guide is under {Help}, and it needs no internet.

### export | Send your song to somebody | 3
- menu:file :: Open {File} and choose {Export audio...}.
- - :: {Easy} gives you an MP3 for messages and a 24-bit WAV for everything else. Choose one, or both.
- - :: AQUILA writes the whole song, faster than it plays.
- - :: Listen to it once on your phone. What is missing there is missing for most people who will hear it.

## Record

### sound-card | Connect your speakers and microphone | 4
- key:audio-device :: Choose here what you listen through: headphones, loudspeakers or an audio interface.
- key:audio-buffer :: This is the delay. Small for playing and singing, larger if you hear crackles.
- key:midi :: A keyboard with a USB cable appears on this page. Switch it on, and press a key to try it.
- - :: That is all. AQUILA remembers it for the next time.

### record-voice | Record your voice | 5
- hint:New track > tracks :: Click {New track} and choose {Record}. In the list that opens, choose the input of your microphone.
- hint:Arm this track for recording, then press Play. Right-click to choose an audio input.|win:playlist :: The red R says that the track is ready. Speak: its level should move, and never reach the end.
- hint:Recording lead-in (Ctrl+P) - right-click for count-in or pre-roll :: With this on, AQUILA counts before it records, so that you come in on time.
- key:transport > plays :: Put on headphones, so that the microphone does not hear the song. Press Play, and sing.
- key:transport > stops :: The space bar stops. What you sang lies on the track as a block.
- win:playlist :: Not happy? Go back to the start and sing again. Every take is kept, and you choose the best parts later.

### best-takes | Choose the best of many takes | 4
- key:track-menu|win:playlist :: Right-click the head of the track, then {Clips and takes} and {Create take lanes / comp}.
- key:comp|win:playlist :: Press G for the comp tool, and drag over the part you like best in each take.
- win:playlist :: The chosen parts make one voice. Listen to the joins, and move them to where you breathe.
- - :: The other takes stay under it. You can change your mind a year from now.

### tune-voice | Tune a voice | 4
- key:vocal|win:playlist :: A track with a voice has a small microphone. Click it, and the notes you sang open under the track.
- - :: Each block is one of your notes. Drag it up or down to the line where it belongs.
- - :: {Correct} puts all of them on the key of the song. A little less than all sounds more like a person.
- - :: The recording itself never changes. Switch the tuning off and your voice is as it was.

### keyboard | Play an instrument and record it | 4
- hint:New track > channels :: Click {New track}, choose {Instrument}, and pick one that you would like to play.
- run:Computer MIDI keyboard :: Play it on a MIDI keyboard. Without one, switch this on and the letters of the computer play notes.
- key:record :: While this button is red, the notes you play are kept. A new instrument switches it on by itself.
- key:transport > plays :: Press Play and play along. The space bar stops.
- key:piano-notes|win:piano :: Here is what you played. Drag a wrong note to the right line. {Apply} under {Quantize} puts late ones on time.

## Write

### melody | Draw a melody | 5
- win:piano :: High notes are above, low notes below, and time goes to the right.
- key:piano-notes > notes 3 :: Click in the grid to put a note. Drag it to move it, and pull its edge to make it longer.
- key:transport > plays :: Press Play and write while it goes round. That is the quickest way to hear what fits.
- hint:Choose piano roll key & hint:Choose piano roll scale & hint:Shows which rows belong to the scale|key:chords :: Not sure which notes fit together? Choose a key and a scale here, and tick {Highlight it}: the rows that fit are lighter.
- key:piano-expression :: The bars at the bottom are how hard each note is played. Uneven ones sound more like a hand.

### chords | Write chords without theory | 4
- key:chords :: This opens a page with every chord that fits your key. Alt+P does the same.
- - :: Click a card to choose a chord, and hear it. Put three or four in a row.
- - :: Play the draft with the song while you change it. Nothing is written yet.
- - :: {Insert notes} puts the chords into the piano roll as ordinary notes, yours to move.

### chop | Chop a sample | 4
- key:browser|win:browser :: Find a loop or a piece of a record, and drag it into the song.
- win:playlist :: Right-click it, then {Time / stretching} and {Slice at transients…}. AQUILA finds every hit.
- win:playlist :: Each piece is now a block of its own. Move them, leave some out, play them in another order.
- - :: To play the pieces on a keyboard, choose {Audio processing} and {Send source to ML Chop}: every piece has a key.

### loop-tempo | Use a loop at the right speed | 3
- win:playlist :: The first loop you drop into a new song gives it its speed and its key.
- key:stretch :: With this on, pull the edge of a loop and it gets longer without changing its pitch.
- win:playlist :: {Detect tempo and key}, when you right-click a loop, says what it found. {Fit to the song} does the rest.

### players | Let others play with you | 4
- key:track-menu|win:playlist :: Right-click the head of a track, then {ML Arranger} and {Add drummer}. The drummer follows what is on it.
- - :: There is a bass player too, and one each for keys, synth and guitar. They follow your chords.
- hint:Open Arranger generator :: This is their room: choose a style, move the sections, and draw how much energy each one has.
- - :: What they play are ordinary notes. Change them, or give them another sound.

### stuck | When you do not know how to go on | 3
- run:What now? :: This looks at your song and lays three ideas on the table. What is missing comes first. In an empty song they are ways to begin.
- - :: Click an idea to hear it, then compare {With it} and {Without it}. Both are equally loud, so that only your ears decide.
- - :: {Keep it} puts it into your song, and three new ideas are made of what is there then. One Undo takes it out again.
- - :: Went the wrong way? {Hear how it was…} stands in the same menu of the Playlist: there you hear the song as it was, and bring back what was better.

### study | Learn from a song you like | 4
- run:How is it made?… :: Choose a song from your disk. AQUILA listens to it and shows its parts, those that are alike in one colour.
- - :: Click a part to hear it. The line shows how full every bar is: listen to what happens just before the chorus.
- - :: Below you see when the lows, the rhythm, the mids and the highs come in. Few songs begin with all of them at once.
- - :: {Lay its plan in the Playlist} writes its parts over your bars, with empty blocks to fill. What comes back is one pattern, so you write it once.

## Mix

### balance | Make everything fit together | 5
- win:mixer :: Every strip is a track. Pull all of them down, and begin with the one that matters most.
- key:mixer-level :: This is how loud it is. Bring up the voice or the drums first, and the rest around them.
- hint:Solo; Alt-click solo with inputs|hint:Solo track (with Alt: the whole group) :: S plays a track alone. Use it to find a fault, never to decide how loud a thing should be.
- win:mixer :: Two sounds in one place hide each other. Turn one a little to the left, and the other to the right.
- key:transport :: Now listen very quietly. What you still hear is what stands in front.

### effects | Add an effect | 3
- hint:Add an effect|key:effect-slot > effects :: Click an empty place on the strip and choose an effect: an echo, a compressor, an equaliser.
- - :: Its window opens. Begin with a preset from the list at the top, then turn one knob at a time.
- - :: Listen with the effect, then without it, at the same loudness. Keep it only if you miss it.

### ears | Better 1 or 2? | 3
- win:mixer :: Right-click a strip and choose Better 1 or 2? The song plays, and a window with two records opens.
- - :: Press what is playing: a voice, drums, a bass. The two records take turns. They are equally loud, only the sound changes.
- - :: Press This one under the record you like better. If you hear no difference, say so: that helps too.
- - :: After twelve answers it shows what you like. Before and After compare it with the sound as it was.

### reverb | One room for everybody | 4
- win:mixer :: Instead of a reverb on every track, one strip has it, and the others send to it.
- hint:Add more tracks|win:mixer :: Make a new strip here, and put a reverb on it.
- key:mixer-send|win:mixer :: Choose a track, then click the arrow under the strip with the reverb. The small knob there is how much of it goes.
- - :: What is far away gets more, what is close gets less. That alone makes a song sound deep.

### duck | Make room for the kick | 3
- win:mixer :: When the kick and the bass play together, one of them has to give way for a moment.
- key:mixer-send|win:mixer :: Choose the strip of the kick. Then right-click the arrow under the bass and choose {Quick Sidechain}.
- key:transport :: Press Play. The bass steps back at each kick, and both are clear.

### assistants | Ask an assistant | 4
- hint:Mix Assistant|win:mixer :: {Mix Assistant} listens to every track and proposes levels, panning and a little cleaning.
- - :: It is a start, not a judge. Every fader it moves is yours to move again, and Ctrl+Z takes its work back.
- key:master-assistant :: At the end this one makes the whole song as loud and as full as the ones you know.
- - :: Compare with it on and off at the same loudness. Louder always seems better, and often is not.

## On stage and with others

### karaoke | Sing with Karaoke | 3
- run:Karaoke with Autotune :: Open the stage and drop a song on it. AQUILA takes the singer out, finds the key and opens your microphone.
- - :: The words run large in the middle. Your voice comes back at once, and in tune if you want.
- - :: {Just sing} needs no song: play the music on a phone, and the stage gives you the microphone with its echo.

### stems | Split a song into its parts | 4
- hint:New track :: Click {New track} and choose {Split song}, then a song of yours.
- - :: Choose which parts you want: voice, drums, bass and the rest. The first time AQUILA asks to download the model that does it.
- win:playlist :: Each part is a track of its own. Silence the voice and you have the backing.
- - :: To practise, use the speed and the key at the top: slower, or where your voice feels at home. The song stays as it is.

### live | Play live | 4
- run:Live... :: This is your screen for the stage. The keys play the instrument you had chosen. Press the plus and add another one: now they sound together.
- - :: Drag an end of a coloured bar above the keyboard. Each hand can have an instrument of its own.
- - :: {+ Sound} makes the next sound of the song, and the arrows go from one to the other. Notes you still hold ring on.
- - :: The round buttons at the top silence the microphones, the backing or everything in a moment. Try them before you need them.
- - :: Go through the whole set once at home, with the same cables and the same loudspeakers.

### phone | Use your phone as a remote | 3
- run:Remote... :: Your phone can start, stop and record: handy when the microphone is in another room.
- - :: Switch it on, scan the code, and write the six digits on the phone. Then confirm on the computer.
- - :: Nobody gets in without that, and switching it off ends every session.

### memory | Get back what you just played | 3
- run:Memory... :: You played something good and had not pressed Record? This keeps the last minutes for you.
- - :: Switch it on once. Nothing goes to the disk until you take a piece.
- - :: Pull the handles around the good part, and it becomes a block in your song.

### looks | Make AQUILA yours | 3
- key:theme :: Choose how AQUILA looks. Nothing in your songs changes.
- menu:view :: {Simple mode} in {View} hides what a first song does not need. Switch it off when you want everything.
- key:controls :: Every key and every wheel can do something else. Change what your hands expect.
