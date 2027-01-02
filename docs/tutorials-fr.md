<!-- Les tutoriels dans AQUILA, avec les mêmes pas et les mêmes {noms} que tutorials.md. Comment se lit une ligne : crates/os-app/src/help/tour.rs. -->

## Commencer ici

### first-beat | Votre premier beat | 5
- win:playlist > channels :: Un nouveau morceau demande comment commencer. Choisissez {Drums} : une piste avec une batterie apparaît. Pas de cartes ? Cliquez d'abord sur {New track}.
- win:rack :: Voici une grosse caisse, une caisse claire et un charleston. Chaque ligne est un son, chaque carré un instant. Seize carrés font une mesure.
- key:rack-steps > notes :: Allumez le premier carré de Kick. Quatre carrés font un temps.
- key:rack-step-1-5|key:rack-steps > notes 3 :: Maintenant ses carrés 5, 9 et 13 : une grosse caisse sur chaque temps.
- key:transport > plays :: Appuyez sur Lecture, ou sur la barre d'espace. Le beat tourne pendant que vous le changez.
- key:rack-step-2-5|key:rack-steps > notes 4 :: Mettez Snare sur 5 et 13, puis Hat un carré sur deux. Rien ne peut casser : Ctrl+Z annule chaque pas.
- key:transport > stops :: La barre d'espace l'arrête. C'est un beat, et il est à vous.

### first-song | D'un beat à un morceau | 5
- win:playlist :: Voici tout le morceau, de gauche à droite. Chaque ligne est une piste, et chaque bloc joue ce qu'il contient.
- win:playlist > clips :: Cliquez sur un bloc et appuyez sur Ctrl+B : il y en a un autre après. Un bloc se fait glisser, et s'allonge par son bord.
- hint:New track > channels :: Cliquez sur {New track} et choisissez {Instrument}. Une basse ou un piano va bien avec un beat.
- key:piano-notes|win:piano > notes 4 :: Ses notes s'écrivent ici. Cliquez-en quelques-unes dans la grille, puis la barre d'espace les fait entendre avec le beat.
- win:playlist > edits :: Faites glisser le nouveau bloc plus à droite, pour qu'il entre plus tard. Un morceau vit de ce qui vient et s'en va.
- menu:file :: Ouvrez {File} et choisissez {Save}. Enregistrez souvent.

### find | Tout trouver dans AQUILA | 2
- hint:Search functions (Ctrl+Shift+F) :: Inutile de retenir où se trouve une chose. Cliquez sur la loupe, ou appuyez sur Ctrl+Shift+F, et écrivez ce que vous voulez faire.
- - :: Les mots marchent en anglais et dans votre langue, dans n'importe quel ordre : réverbe, diviser, métronome. Entrée le fait aussitôt.
- key:browser|win:browser :: Sur le côté se trouvent vos sons, les instruments et les effets. Cherchez en haut, puis glissez ce qui vous plaît dans le morceau.
- menu:help :: Laissez le pointeur sur une commande et elle dit ce qu'elle fait. Tout le guide est sous {Help}, sans internet.

### export | Envoyer le morceau à quelqu'un | 3
- menu:file :: Ouvrez {File} et choisissez {Export audio...}.
- - :: {Easy} donne un MP3 pour les messages et un WAV 24 bits pour tout le reste. Choisissez l'un, ou les deux.
- - :: AQUILA écrit tout le morceau, plus vite qu'il ne joue.
- - :: Écoutez-le une fois sur votre téléphone. Ce qui manque là manquera à presque tout le monde.

## Enregistrer

### sound-card | Brancher enceintes et micro | 4
- key:audio-device :: Choisissez ici avec quoi vous écoutez : casque, enceintes ou interface audio.
- key:audio-buffer :: Ceci est le retard. Petit pour jouer et chanter, plus grand si vous entendez des craquements.
- key:midi :: Un clavier USB apparaît sur cette page. Activez-le, et appuyez sur une touche pour l'essayer.
- - :: C'est tout. AQUILA s'en souvient pour la prochaine fois.

### record-voice | Enregistrer votre voix | 5
- hint:New track > tracks :: Cliquez sur {New track} et choisissez {Record}. Dans la liste qui s'ouvre, prenez l'entrée de votre micro.
- hint:Arm this track for recording, then press Play. Right-click to choose an audio input.|win:playlist :: Le R rouge dit que la piste est prête. Parlez : son niveau doit bouger, sans jamais arriver au bout.
- hint:Recording lead-in (Ctrl+P) - right-click for count-in or pre-roll :: Activé, AQUILA compte avant d'enregistrer, et vous entrez à temps.
- key:transport > plays :: Mettez un casque, pour que le micro n'entende pas le morceau. Appuyez sur Lecture, et chantez.
- key:transport > stops :: La barre d'espace arrête. Ce que vous avez chanté est un bloc sur la piste.
- win:playlist :: Pas content de la prise ? Revenez au début et chantez encore. Toutes sont gardées, et vous choisirez les meilleures parties.

### best-takes | Choisir le meilleur de plusieurs prises | 4
- key:track-menu|win:playlist :: Clic droit sur la tête de la piste, puis {Clips and takes} et {Create take lanes / comp}.
- key:comp|win:playlist :: Appuyez sur G pour l'outil de comping, et glissez sur la partie que vous préférez dans chaque prise.
- win:playlist :: Les parties choisies font une seule voix. Écoutez les raccords, et placez-les là où vous respirez.
- - :: Les autres prises restent dessous. Vous pouvez changer d'avis dans un an.

### tune-voice | Accorder une voix | 4
- key:vocal|win:playlist :: Une piste avec une voix a un petit micro. Cliquez dessus : les notes chantées s'ouvrent sous la piste.
- - :: Chaque bloc est une de vos notes. Glissez-le vers le haut ou le bas sur la bonne ligne.
- - :: {Correct} les place toutes dans la tonalité du morceau. Un peu moins que tout sonne plus humain.
- - :: L'enregistrement ne change jamais. Coupez l'accordage et votre voix est comme avant.

### keyboard | Jouer un instrument et l'enregistrer | 4
- hint:New track > channels :: Cliquez sur {New track}, choisissez {Instrument}, et prenez celui que vous aimeriez jouer.
- run:Computer MIDI keyboard :: Jouez-le sur un clavier MIDI. Sans clavier, activez ceci : les lettres de l'ordinateur jouent des notes.
- key:record :: Tant que ce bouton est rouge, les notes jouées sont gardées. Un nouvel instrument l'allume tout seul.
- key:transport > plays :: Appuyez sur Lecture et jouez avec le morceau. La barre d'espace arrête.
- key:piano-notes|win:piano :: Voici ce que vous avez joué. Glissez une fausse note sur la bonne ligne. {Apply}, sous {Quantize}, remet les retardataires à l'heure.

## Écrire

### melody | Dessiner une mélodie | 5
- win:piano :: Les notes aiguës sont en haut, les graves en bas, et le temps va vers la droite.
- key:piano-notes > notes 3 :: Cliquez dans la grille pour poser une note. Glissez-la pour la déplacer, tirez son bord pour l'allonger.
- key:transport > plays :: Appuyez sur Lecture et écrivez pendant que ça tourne. C'est le plus rapide pour entendre ce qui va.
- hint:Choose piano roll key & hint:Choose piano roll scale & hint:Shows which rows belong to the scale|key:chords :: Vous ne savez pas quelles notes vont ensemble ? Choisissez ici une tonalité et une gamme, et cochez {Highlight it} : les bonnes lignes sont plus claires.
- key:piano-expression :: Les barres du bas sont la force de chaque note. Un peu inégales, elles semblent jouées à la main.

### chords | Des accords sans théorie | 4
- key:chords :: Ceci ouvre une page avec tous les accords de votre tonalité. Alt+P fait de même.
- - :: Cliquez sur une carte pour choisir un accord, et écoutez-le. Mettez-en trois ou quatre à la suite.
- - :: Jouez le brouillon avec le morceau pendant que vous le changez. Rien n'est encore écrit.
- - :: {Insert notes} place les accords dans le piano roll : des notes ordinaires, que vous pouvez déplacer.

### chop | Découper un sample | 4
- key:browser|win:browser :: Trouvez une boucle ou un extrait de disque, et glissez-le dans le morceau.
- win:playlist :: Clic droit, puis {Time / stretching} et {Slice at transients…}. AQUILA trouve chaque coup.
- win:playlist :: Chaque bout est maintenant un bloc à part. Déplacez-les, enlevez-en, jouez-les dans un autre ordre.
- - :: Pour jouer les bouts au clavier, choisissez {Audio processing} et {Send source to ML Chop} : chaque bout a sa touche.

### loop-tempo | Une boucle à la bonne vitesse | 3
- win:playlist :: La première boucle posée dans un nouveau morceau lui donne sa vitesse et sa tonalité.
- key:stretch :: Activé, tirez le bord d'une boucle et elle s'allonge sans changer de hauteur.
- win:playlist :: {Detect tempo and key}, au clic droit sur une boucle, dit ce qu'il a trouvé. {Fit to the song} fait le reste.

### players | Se faire accompagner | 4
- key:track-menu|win:playlist :: Clic droit sur la tête d'une piste, puis {ML Arranger} et {Add drummer}. Le batteur suit ce qui s'y trouve.
- - :: Il y a aussi un bassiste, un clavier, un synthé et un guitariste. Ils suivent vos accords.
- hint:Open Arranger generator :: Voici leur pièce : choisissez un style, déplacez les sections, et dessinez l'énergie de chacune.
- - :: Ce qu'ils jouent, ce sont des notes ordinaires. Changez-les, ou donnez-leur un autre son.

### stuck | Quand vous ne savez pas comment continuer | 3
- run:What now? :: AQUILA regarde votre morceau et pose trois idées sur la table. D’abord ce qui manque. Dans un morceau vide, ce sont des façons de commencer.
- - :: Cliquez sur une idée pour l’entendre, puis comparez {With it} et {Without it}. Les deux ont le même volume : seules vos oreilles décident.
- - :: {Keep it} la place dans votre morceau, et trois nouvelles idées naissent de ce qui s’y trouve. Une seule annulation la retire.
- - :: Mauvaise direction ? {Hear how it was…} est dans le même menu de la Playlist : vous y entendez le morceau comme il était, et vous reprenez ce qui était mieux.

### study | Apprendre d’un morceau que vous aimez | 4
- run:How is it made?… :: Choisissez un morceau de votre disque. AQUILA l’écoute et montre ses parties, celles qui se ressemblent de la même couleur.
- - :: Cliquez sur une partie pour l’entendre. La ligne montre combien chaque mesure est remplie : écoutez ce qui se passe juste avant le refrain.
- - :: En dessous, vous voyez quand entrent les graves, le rythme, les médiums et les aigus. Peu de morceaux commencent avec tout à la fois.
- - :: {Lay its plan in the Playlist} écrit ses parties au-dessus de vos mesures, avec des blocs vides à remplir. Ce qui revient est un seul pattern : vous l’écrivez une fois.

## Mixer

### balance | Faire tenir le tout ensemble | 5
- win:mixer :: Chaque tranche est une piste. Baissez-les toutes, et commencez par celle qui compte le plus.
- key:mixer-level :: Voici le volume. Montez d'abord la voix ou la batterie, puis le reste autour.
- hint:Solo; Alt-click solo with inputs|hint:Solo track (with Alt: the whole group) :: S joue une piste seule. Cela sert à trouver un défaut, jamais à décider d'un volume.
- win:mixer :: Deux sons au même endroit se cachent. Mettez l'un un peu à gauche, et l'autre à droite.
- key:transport :: Écoutez maintenant très doucement. Ce que vous entendez encore est ce qui est devant.

### effects | Ajouter un effet | 3
- hint:Add an effect|key:effect-slot > effects :: Cliquez sur une place vide de la tranche et choisissez un effet : un écho, un compresseur, un égaliseur.
- - :: Sa fenêtre s'ouvre. Partez d'un preset de la liste du haut, puis tournez un bouton à la fois.
- - :: Écoutez avec l'effet, puis sans, au même volume. Gardez-le seulement s'il vous manque.

### ears | Plutôt 1 ou 2 ? | 3
- win:mixer :: Faites un clic droit sur une tranche et choisissez Plutôt 1 ou 2 ? Le morceau joue, et une fenêtre avec deux disques s'ouvre.
- - :: Indiquez ce qui joue : une voix, une batterie, une basse. Les deux disques jouent à tour de rôle. Ils ont le même volume, seul le son change.
- - :: Cliquez sur This one sous le disque que vous préférez. Si vous n'entendez pas de différence, dites-le : cela aide aussi.
- - :: Après douze réponses, il montre ce que vous aimez. Before et After le comparent au son d'origine.

### reverb | Une pièce pour tous | 4
- win:mixer :: Au lieu d'une réverbe par piste, une seule tranche en a une, et les autres lui envoient leur son.
- hint:Add more tracks|win:mixer :: Créez ici une nouvelle tranche, et mettez-y une réverbe.
- key:mixer-send|win:mixer :: Choisissez une piste, puis cliquez sur la flèche sous la tranche avec la réverbe. Le petit bouton dit combien y va.
- - :: Ce qui est loin en reçoit plus, ce qui est près en reçoit moins. Cela suffit à donner de la profondeur.

### duck | Faire de la place à la grosse caisse | 3
- win:mixer :: Quand la grosse caisse et la basse jouent ensemble, l'une doit céder un instant.
- key:mixer-send|win:mixer :: Choisissez la tranche de la grosse caisse. Puis clic droit sur la flèche sous la basse et {Quick Sidechain}.
- key:transport :: Appuyez sur Lecture. La basse recule à chaque coup, et les deux sont claires.

### assistants | Demander à un assistant | 4
- hint:Mix Assistant|win:mixer :: {Mix Assistant} écoute chaque piste et propose des volumes, des places et un peu de nettoyage.
- - :: C'est un début, pas un juge. Chaque curseur qu'il bouge reste à vous, et Ctrl+Z reprend son travail.
- key:master-assistant :: À la fin, celui-ci rend le morceau aussi fort et plein que ceux que vous connaissez.
- - :: Comparez avec et sans, au même volume. Plus fort semble toujours mieux, et ne l'est souvent pas.

## Sur scène et avec les autres

### karaoke | Chanter avec le Karaoké | 3
- run:Karaoke with Autotune :: Ouvrez la scène et déposez-y une chanson. AQUILA retire la voix, trouve la tonalité et ouvre votre micro.
- - :: Les paroles défilent en grand au milieu. Votre voix revient aussitôt, et juste si vous voulez.
- - :: {Just sing} n'a besoin d'aucune chanson : jouez la musique sur un téléphone, et la scène vous donne le micro avec son écho.

### stems | Séparer une chanson en parties | 4
- hint:New track :: Cliquez sur {New track} et choisissez {Split song}, puis une de vos chansons.
- - :: Choisissez les parties : voix, batterie, basse et le reste. La première fois, AQUILA demande à télécharger le modèle qui le fait.
- win:playlist :: Chaque partie est une piste. Coupez la voix et vous avez l'accompagnement.
- - :: Pour travailler, la vitesse et la tonalité sont en haut : plus lentement, ou là où votre voix est à l'aise. La chanson ne change pas.

### live | Jouer en direct | 4
- run:Live... :: Voici votre écran pour la scène. Les touches jouent l'instrument que vous aviez choisi. Appuyez sur le plus et ajoutez-en un autre : maintenant ils jouent ensemble.
- - :: Faites glisser une extrémité d'une barre colorée au-dessus du clavier. Chaque main peut avoir son propre instrument.
- - :: {+ Sound} crée le son suivant du morceau, et les flèches passent de l'un à l'autre. Les notes que vous tenez encore continuent.
- - :: Les boutons ronds en haut coupent en un instant les micros, l'accompagnement ou tout. Essayez-les avant d'en avoir besoin.
- - :: Faites toute la liste une fois chez vous, avec les mêmes câbles et les mêmes enceintes.

### phone | Le téléphone comme télécommande | 3
- run:Remote... :: Votre téléphone peut lancer, arrêter et enregistrer : pratique quand le micro est dans une autre pièce.
- - :: Activez-le, scannez le code, et tapez les six chiffres sur le téléphone. Puis confirmez sur l'ordinateur.
- - :: Sans cela personne n'entre, et le couper termine toutes les sessions.

### memory | Retrouver ce que vous venez de jouer | 3
- run:Memory... :: Vous avez joué quelque chose de bien sans appuyer sur Record ? Ceci garde les dernières minutes.
- - :: Activez-la une fois. Rien ne va sur le disque tant que vous n'en prenez pas un bout.
- - :: Serrez les poignées autour de la bonne partie, et elle devient un bloc du morceau.

### looks | AQUILA à votre façon | 3
- key:theme :: Choisissez l'allure d'AQUILA. Rien ne change dans vos morceaux.
- menu:view :: {Simple mode}, dans {View}, cache ce dont un premier morceau n'a pas besoin. Coupez-le quand vous voulez tout.
- key:controls :: Chaque touche et chaque molette peut faire autre chose. Changez ce que vos mains attendent.
