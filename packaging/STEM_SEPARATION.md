# Stem separation

Right-click a Playlist audio clip and choose **Stem separation...**. The window shows the song as one wave that opens into its parts; what is switched off stays in **Everything else**. `crates/os-stems/README.md` tells which networks do the work, where they come from and how fast they are.

- Everything runs inside AQUILA, on threads of its own, and no audio leaves the computer. There is no Python in it any more. Versions before 2027 installed one in `Stem separation/demucs-*`; AQUILA offers once to remove it (`stem_old_engine.rs`).
- Networks are downloaded only when somebody presses the button that says so, into `Stem separation/models` of the user folder. A download that breaks off goes on where it was.
- The parts are WAV files in `Stem separation/Separated`, which the project refers to. They lie on tracks under the source with its timing. **Original** says whether the source clip or its track is muted, **Group Playlist tracks** puts the parts in its group, **Assign to new Mixer tracks** gives each an unused insert. Any missing free row, insert or file stops the work before the project changes, and all of it is one step of Undo.
- **Back to the song** closes the window while the work goes on: the networks then take half of their threads, the clip shows how far they are, and the tracks come when no window, menu, drag or recording is open. Another project ends the work. Cancelling never brings in half a result.
- What was found in a song is kept in `Song memory`, so the same song is never worked on twice.

`cargo test --locked -p os-app stem_` and `cargo test --locked -p os-stems` need neither a network connection nor a model.
