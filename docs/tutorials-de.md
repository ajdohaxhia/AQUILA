<!-- Die Anleitungen in AQUILA, mit denselben Schritten und denselben {Namen}. Wie eine Zeile gelesen wird: crates/os-app/src/help/tour.rs. -->

## Hier beginnen

### first-beat | Machen Sie Ihren ersten Beat | 5
- win:playlist > channels :: Ein neuer Song fragt, wie Sie beginnen möchten. Wählen Sie {Drums}, und eine Spur mit einem Schlagzeug erscheint. Keine Karten? Klicken Sie zuerst auf {New track}.
- win:rack :: Hier sind eine Kick, eine Snare und eine Hi-Hat. Jede Reihe ist ein Klang, jedes Quadrat ein Moment. Sechzehn Quadrate sind ein Takt.
- key:rack-steps > notes :: Schalten Sie das erste Quadrat der Kick ein. Vier Quadrate sind eine Zählzeit.
- key:rack-step-1-5|key:rack-steps > notes 3 :: Jetzt die Quadrate 5, 9 und 13 in derselben Reihe: eine Kick auf jede Zählzeit.
- key:transport > plays :: Drücken Sie auf Wiedergabe oder die Leertaste. Der Beat läuft weiter, während Sie ihn ändern.
- key:rack-step-2-5|key:rack-steps > notes 4 :: Setzen Sie Snare auf die Quadrate 5 und 13, dann Hat auf jedes zweite Quadrat. Nichts kann kaputtgehen: Ctrl+Z nimmt jeden Schritt zurück.
- key:transport > stops :: Die Leertaste hält ihn an. Das ist ein Beat – und er gehört Ihnen.

### first-song | Aus einem Beat wird ein Song | 5
- win:playlist :: Hier sehen Sie den ganzen Song, von links nach rechts. Jede Zeile ist eine Spur, und jeder Block spielt, was in ihm steckt.
- win:playlist > clips :: Klicken Sie auf einen Block und drücken Sie Ctrl+B: Danach folgt ein weiterer. Blöcke lassen sich ziehen und am Rand länger machen.
- hint:New track > channels :: Klicken Sie auf {New track} und wählen Sie {Instrument}. Ein Bass oder ein Klavier passt gut zu einem Beat.
- key:piano-notes|win:piano > notes 4 :: Hier werden seine Noten geschrieben. Klicken Sie ein paar ins Raster und drücken Sie dann die Leertaste, um sie mit dem Beat zu hören.
- win:playlist > edits :: Ziehen Sie den neuen Block weiter nach rechts, damit er später einsetzt. Ein Song lebt davon, was kommt und geht.
- menu:file :: Öffnen Sie {File} und wählen Sie {Save}. Speichern Sie oft.

### find | Alles in AQUILA finden | 2
- hint:Search functions (Ctrl+Shift+F) :: Sie müssen sich nie merken, wo etwas ist. Klicken Sie auf die Lupe oder drücken Sie Ctrl+Shift+F und schreiben Sie, was Sie tun möchten.
- - :: Wörter funktionieren auf Englisch und in Ihrer Sprache, in beliebiger Reihenfolge: Hall, teilen, Metronom. Enter führt es sofort aus.
- key:browser|win:browser :: Hier an der Seite sind Ihre Klänge, die Instrumente und die Effekte. Suchen Sie oben und ziehen Sie dann, was Ihnen gefällt, in den Song.
- menu:help :: Bleiben Sie mit dem Zeiger auf einem Bedienelement stehen, und es sagt Ihnen, was es tut. Das ganze Handbuch steht unter {Help} und braucht kein Internet.

### export | Ihren Song an jemanden schicken | 3
- menu:file :: Öffnen Sie {File} und wählen Sie {Export audio...}.
- - :: {Easy} gibt Ihnen eine MP3 für Nachrichten und eine 24-Bit-WAV für alles andere. Wählen Sie eine oder beide.
- - :: AQUILA schreibt den ganzen Song, schneller als er spielt.
- - :: Hören Sie ihn sich einmal auf dem Handy an. Was dort fehlt, fehlt auch den meisten, die ihn hören werden.

## Aufnehmen

### sound-card | Lautsprecher und Mikrofon verbinden | 4
- key:audio-device :: Wählen Sie hier, worüber Sie hören: Kopfhörer, Lautsprecher oder ein Audiointerface.
- key:audio-buffer :: Das ist die Verzögerung. Klein zum Spielen und Singen, größer, wenn Sie Knacken hören.
- key:midi :: Eine Tastatur mit USB-Kabel erscheint auf dieser Seite. Schalten Sie sie ein und drücken Sie eine Taste, um sie zu probieren.
- - :: Das ist alles. AQUILA merkt es sich für das nächste Mal.

### record-voice | Ihre Stimme aufnehmen | 5
- hint:New track > tracks :: Klicken Sie auf {New track} und wählen Sie {Record}. In der Liste, die sich öffnet, wählen Sie den Eingang Ihres Mikrofons.
- hint:Arm this track for recording, then press Play. Right-click to choose an audio input.|win:playlist :: Das rote R zeigt, dass die Spur bereit ist. Sprechen Sie: Der Pegel soll sich bewegen und nie bis ganz nach oben gehen.
- hint:Recording lead-in (Ctrl+P) - right-click for count-in or pre-roll :: Ist das eingeschaltet, zählt AQUILA vor der Aufnahme ein, damit Sie pünktlich einsetzen.
- key:transport > plays :: Setzen Sie Kopfhörer auf, damit das Mikrofon den Song nicht hört. Drücken Sie auf Wiedergabe und singen Sie.
- key:transport > stops :: Die Leertaste hält an. Was Sie gesungen haben, liegt als Block auf der Spur.
- win:playlist :: Nicht zufrieden? Gehen Sie an den Anfang zurück und singen Sie noch einmal. Jeder Take bleibt erhalten, und die besten Stellen wählen Sie später aus.

### best-takes | Die besten von vielen Takes wählen | 4
- key:track-menu|win:playlist :: Machen Sie einen Rechtsklick auf den Spurkopf, dann auf {Clips and takes} und {Create take lanes / comp}.
- key:comp|win:playlist :: Drücken Sie G für das Comp-Werkzeug und ziehen Sie über die Stelle, die Ihnen in jedem Take am besten gefällt.
- win:playlist :: Die gewählten Teile ergeben eine Stimme. Hören Sie auf die Übergänge und verschieben Sie sie dorthin, wo Sie atmen.
- - :: Die anderen Takes bleiben darunter. Sie können Ihre Meinung auch in einem Jahr noch ändern.

### tune-voice | Eine Stimme stimmen | 4
- key:vocal|win:playlist :: Eine Spur mit einer Stimme hat ein kleines Mikrofon. Klicken Sie darauf, und die Noten, die Sie gesungen haben, öffnen sich unter der Spur.
- - :: Jeder Block ist eine Ihrer Noten. Ziehen Sie ihn nach oben oder unten auf die Linie, auf die sie gehört.
- - :: {Correct} setzt alle auf die Tonart des Songs. Etwas weniger Korrektur klingt mehr nach einem Menschen.
- - :: Die Aufnahme selbst ändert sich nie. Schalten Sie die Stimmung aus, und Ihre Stimme ist wie zuvor.

### keyboard | Ein Instrument spielen und aufnehmen | 4
- hint:New track > channels :: Klicken Sie auf {New track}, wählen Sie {Instrument} und suchen Sie sich eines aus, das Sie spielen möchten.
- run:Computer MIDI keyboard :: Spielen Sie auf einem MIDI-Keyboard. Ohne eines schalten Sie dies ein, und die Buchstaben des Computers spielen Noten.
- key:record :: Solange diese Taste rot ist, werden die Noten, die Sie spielen, festgehalten. Ein neues Instrument schaltet sie von selbst ein.
- key:transport > plays :: Drücken Sie auf Wiedergabe und spielen Sie mit. Die Leertaste hält an.
- key:piano-notes|win:piano :: Hier sehen Sie, was Sie gespielt haben. Ziehen Sie eine falsche Note auf die richtige Linie. {Apply} unter {Quantize} holt die zu späten Noten in den Takt.

## Schreiben

### melody | Eine Melodie zeichnen | 5
- win:piano :: Hohe Noten stehen oben, tiefe unten, und die Zeit läuft nach rechts.
- key:piano-notes > notes 3 :: Klicken Sie ins Raster, um eine Note zu setzen. Ziehen Sie sie, um sie zu verschieben, und an ihrem Rand, um sie länger zu machen.
- key:transport > plays :: Drücken Sie auf Wiedergabe und schreiben Sie, während es läuft. So hören Sie am schnellsten, was passt.
- hint:Choose piano roll key & hint:Choose piano roll scale & hint:Shows which rows belong to the scale|key:chords :: Unsicher, welche Noten zusammenpassen? Wählen Sie hier eine Tonart und eine Skala und setzen Sie ein Häkchen bei {Highlight it}: Die passenden Zeilen sind heller.
- key:piano-expression :: Die Balken unten zeigen, wie kräftig jede Note gespielt wird. Ungleiche klingen mehr nach einer Hand.

### chords | Akkorde ohne Theorie schreiben | 4
- key:chords :: Das öffnet eine Seite mit jedem Akkord, der zu Ihrer Tonart passt. Alt+P tut dasselbe.
- - :: Klicken Sie auf eine Karte, um einen Akkord zu wählen, und hören Sie ihn. Setzen Sie drei oder vier hintereinander.
- - :: Spielen Sie den Entwurf mit dem Song, während Sie ihn ändern. Noch ist nichts geschrieben.
- - :: {Insert notes} setzt die Akkorde als gewöhnliche Noten ins Piano-Roll, die Sie nach Belieben verschieben können.

### chop | Ein Sample zerschneiden | 4
- key:browser|win:browser :: Finden Sie einen Loop oder ein Stück einer Schallplatte und ziehen Sie es in den Song.
- win:playlist :: Machen Sie einen Rechtsklick darauf, dann auf {Time / stretching} und {Slice at transients…}. AQUILA findet jeden Schlag.
- win:playlist :: Jedes Stück ist jetzt ein eigener Block. Verschieben Sie die Blöcke, lassen Sie welche weg, spielen Sie sie in anderer Reihenfolge.
- - :: Um die Stücke auf einer Tastatur zu spielen, wählen Sie {Audio processing} und {Send source to ML Chop}: Jedes Stück hat eine Taste.

### loop-tempo | Einen Loop im richtigen Tempo nutzen | 3
- win:playlist :: Der erste Loop, den Sie in einen neuen Song legen, gibt ihm Tempo und Tonart.
- key:stretch :: Ist das eingeschaltet, ziehen Sie am Rand eines Loops, und er wird länger, ohne seine Tonhöhe zu ändern.
- win:playlist :: {Detect tempo and key} sagt beim Rechtsklick auf einen Loop, was es gefunden hat. {Fit to the song} erledigt den Rest.

### players | Andere mit Ihnen spielen lassen | 4
- key:track-menu|win:playlist :: Machen Sie einen Rechtsklick auf den Spurkopf, dann auf {ML Arranger} und {Add drummer}. Der Schlagzeuger folgt dem, was auf der Spur liegt.
- - :: Es gibt auch einen Bassisten und je einen für Tasten, Synth und Gitarre. Sie folgen Ihren Akkorden.
- hint:Open Arranger generator :: Das ist ihr Raum: Wählen Sie einen Stil, verschieben Sie die Abschnitte und zeichnen Sie, wie viel Energie jeder hat.
- - :: Was sie spielen, sind gewöhnliche Noten. Ändern Sie sie oder geben Sie ihnen einen anderen Klang.

### stuck | Wenn Sie nicht wissen, wie es weitergeht | 3
- run:What now? :: AQUILA sieht sich Ihren Song an und legt drei Ideen auf den Tisch. Zuerst kommt, was fehlt. In einem leeren Song sind es Anfänge.
- - :: Klicken Sie auf eine Idee, um sie zu hören, und vergleichen Sie {With it} und {Without it}. Beide sind gleich laut: Nur Ihre Ohren entscheiden.
- - :: {Keep it} legt sie in Ihren Song, und aus dem, was dann da ist, entstehen drei neue Ideen. Ein Rückgängig nimmt sie wieder heraus.
- - :: Falsch abgebogen? {Hear how it was…} steht im selben Menü der Playlist: Dort hören Sie den Song, wie er war, und holen zurück, was besser war.

### study | Von einem Song lernen, den Sie mögen | 4
- run:How is it made?… :: Wählen Sie einen Song von Ihrer Festplatte. AQUILA hört ihn an und zeigt seine Teile, die gleichen in einer Farbe.
- - :: Klicken Sie auf einen Teil, um ihn zu hören. Die Linie zeigt, wie voll jeder Takt ist: Hören Sie, was kurz vor dem Refrain geschieht.
- - :: Darunter sehen Sie, wann Bässe, Rhythmus, Mitten und Höhen einsetzen. Nur wenige Songs beginnen mit allem zugleich.
- - :: {Lay its plan in the Playlist} schreibt seine Teile über Ihre Takte, mit leeren Blöcken zum Füllen. Was wiederkommt, ist ein Pattern: Sie schreiben es einmal.

## Mischen

### balance | Alles ins Gleichgewicht bringen | 5
- win:mixer :: Jeder Kanalzug ist eine Spur. Ziehen Sie alle herunter und beginnen Sie mit der, die am meisten zählt.
- key:mixer-level :: Das ist die Lautstärke. Heben Sie zuerst die Stimme oder das Schlagzeug an, und den Rest drumherum.
- hint:Solo; Alt-click solo with inputs|hint:Solo track (with Alt: the whole group) :: S lässt eine Spur allein spielen. Nutzen Sie es, um einen Fehler zu finden, nie um zu entscheiden, wie laut etwas sein soll.
- win:mixer :: Zwei Klänge am selben Ort verdecken einander. Drehen Sie den einen etwas nach links und den anderen nach rechts.
- key:transport :: Hören Sie jetzt einmal ganz leise. Was Sie noch hören, steht im Vordergrund.

### effects | Einen Effekt hinzufügen | 3
- hint:Add an effect|key:effect-slot > effects :: Klicken Sie auf einen leeren Platz im Kanalzug und wählen Sie einen Effekt: ein Echo, einen Kompressor, einen Equalizer.
- - :: Sein Fenster öffnet sich. Beginnen Sie mit einem Preset aus der Liste oben und drehen Sie dann einen Regler nach dem anderen.
- - :: Hören Sie mit dem Effekt und dann ohne, bei gleicher Lautstärke. Behalten Sie ihn nur, wenn er Ihnen fehlt.

### ears | Besser 1 oder 2? | 3
- win:mixer :: Machen Sie einen Rechtsklick auf einen Kanalzug und wählen Sie Besser 1 oder 2? Der Song spielt, und ein Fenster mit zwei Schallplatten öffnet sich.
- - :: Drücken Sie, was gerade spielt: eine Stimme, das Schlagzeug, einen Bass. Die beiden Schallplatten wechseln sich ab. Sie sind gleich laut, nur der Klang ändert sich.
- - :: Drücken Sie unter der Schallplatte, die Ihnen besser gefällt, auf „This one“. Wenn Sie keinen Unterschied hören, sagen Sie es: Das hilft auch.
- - :: Nach zwölf Antworten zeigt es Ihnen, was Ihnen gefällt. „Before“ und „After“ vergleichen es mit dem Klang von vorher.

### reverb | Ein Raum für alle | 4
- win:mixer :: Statt eines Halls auf jeder Spur hat ihn nur ein Kanalzug, und die anderen schicken ihren Klang dorthin.
- hint:Add more tracks|win:mixer :: Machen Sie hier einen neuen Kanalzug und legen Sie einen Hall darauf.
- key:mixer-send|win:mixer :: Wählen Sie eine Spur und klicken Sie dann auf den Pfeil unter dem Kanalzug mit dem Hall. Der kleine Regler dort bestimmt, wie viel dorthin geht.
- - :: Was weit weg ist, bekommt mehr, was nah ist, weniger. Allein das gibt dem Song Tiefe.

### duck | Platz für die Kick machen | 3
- win:mixer :: Wenn die Kick und der Bass zusammen spielen, muss einer von beiden für einen Moment zurücktreten.
- key:mixer-send|win:mixer :: Wählen Sie den Kanalzug der Kick. Machen Sie dann einen Rechtsklick auf den Pfeil unter dem Bass und wählen Sie {Quick Sidechain}.
- key:transport :: Drücken Sie auf Wiedergabe. Der Bass tritt bei jeder Kick zurück, und beide sind klar zu hören.

### assistants | Einen Assistenten fragen | 4
- hint:Mix Assistant|win:mixer :: {Mix Assistant} hört sich jede Spur an und schlägt Pegel, Panorama und ein wenig Aufräumen vor.
- - :: Er ist ein Anfang, kein Richter. Jeden Fader, den er verschiebt, können Sie wieder verschieben, und Ctrl+Z nimmt seine Arbeit zurück.
- key:master-assistant :: Am Ende macht dieser den ganzen Song so laut und so voll wie die Songs, die Sie kennen.
- - :: Vergleichen Sie mit und ohne bei gleicher Lautstärke. Lauter scheint immer besser, und oft ist es das nicht.

## Auf der Bühne und mit anderen

### karaoke | Mit Karaoke singen | 3
- run:Karaoke with Autotune :: Öffnen Sie die Bühne und legen Sie einen Song darauf ab. AQUILA nimmt die singende Stimme heraus, findet die Tonart und öffnet Ihr Mikrofon.
- - :: Die Wörter laufen groß in der Mitte. Ihre Stimme kommt sofort zurück, und wenn Sie wollen, auch sauber gestimmt.
- - :: {Just sing} braucht keinen Song: Spielen Sie die Musik auf einem Handy ab, und die Bühne gibt Ihnen das Mikrofon mit seinem Echo.

### stems | Einen Song in seine Teile zerlegen | 4
- hint:New track :: Klicken Sie auf {New track} und wählen Sie {Split song}, dann einen Song von Ihnen.
- - :: Wählen Sie, welche Teile Sie möchten: Stimme, Schlagzeug, Bass und den Rest. Beim ersten Mal bittet AQUILA darum, das Modell herunterzuladen, das dies erledigt.
- win:playlist :: Jeder Teil ist eine eigene Spur. Machen Sie die Stimme stumm, und Sie haben die Begleitung.
- - :: Zum Üben nutzen Sie Tempo und Tonart oben: langsamer oder dort, wo sich Ihre Stimme wohlfühlt. Der Song bleibt, wie er ist.

### live | Live spielen | 4
- run:Live... :: Das ist Ihr Bildschirm für die Bühne. Die Tasten spielen das Instrument, das Sie gewählt hatten. Drücken Sie das Plus und fügen Sie ein weiteres hinzu: Jetzt klingen sie zusammen.
- - :: Ziehen Sie an einem Ende eines farbigen Balkens über der Tastatur. Jede Hand kann ihr eigenes Instrument haben.
- - :: {+ Sound} macht den nächsten Klang des Songs, und mit den Pfeilen geht es von einem zum anderen. Töne, die Sie noch halten, klingen weiter.
- - :: Die runden Tasten oben schalten die Mikrofone, das Playback oder alles in einem Augenblick stumm. Probieren Sie sie aus, bevor Sie sie brauchen.
- - :: Gehen Sie zu Hause einmal die ganze Setlist durch, mit denselben Kabeln und denselben Lautsprechern.

### phone | Ihr Handy als Fernbedienung nutzen | 3
- run:Remote... :: Ihr Handy kann starten, stoppen und aufnehmen: praktisch, wenn das Mikrofon in einem anderen Raum steht.
- - :: Schalten Sie es ein, scannen Sie den Code und schreiben Sie die sechs Ziffern auf dem Handy. Bestätigen Sie dann am Computer.
- - :: Ohne das kommt niemand hinein, und wenn Sie es ausschalten, endet jede Sitzung.

### memory | Zurückholen, was Sie gerade gespielt haben | 3
- run:Memory... :: Sie haben etwas Gutes gespielt und nicht auf Aufnehmen gedrückt? Das hier bewahrt die letzten Minuten für Sie auf.
- - :: Schalten Sie es einmal ein. Nichts landet auf der Festplatte, bis Sie ein Stück nehmen.
- - :: Ziehen Sie die Griffe um den guten Teil, und er wird zu einem Block in Ihrem Song.

### looks | AQUILA ganz nach Ihrem Geschmack | 3
- key:theme :: Wählen Sie, wie AQUILA aussieht. In Ihren Songs ändert sich nichts.
- menu:view :: {Simple mode} in {View} blendet aus, was ein erster Song nicht braucht. Schalten Sie es aus, wenn Sie alles möchten.
- key:controls :: Jede Taste und jedes Rad kann etwas anderes tun. Ändern Sie, was Ihre Hände erwarten.
