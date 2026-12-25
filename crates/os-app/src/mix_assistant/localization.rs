// Copyright (C) 2026 Michael Lane
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

use crate::prefs::language::Language;
use std::borrow::Cow;

pub(super) fn french() -> bool {
    Language::current().french()
}

/// Translate Mix Assistant presentation text near its UI, without changing analysis output.
/// The host's shared translations still supply common labels in the other languages.
pub(super) fn text(source: &str) -> &str {
    let language = Language::current();
    if !language.french() {
        return language.text(source);
    }
    match source {
        "Mix Assistant" => "Assistant de mixage",
        "Mix Prep…" => "Préparer le mix…",
        "Close (Esc)" => "Fermer (Échap)",
        "Drag to move" => "Faire glisser pour déplacer",
        "Included · click to exclude" => "Incluse · cliquer pour exclure",
        "Excluded · click to include" => "Exclue · cliquer pour inclure",
        "Genre" => "Genre",
        "Strength" => "Intensité",
        "Conservative" => "Modérée",
        "Medium" => "Moyenne",
        "Aggressive" => "Prononcée",
        "Gentle" => "Douce",
        "Strong" => "Forte",
        "Processing" => "Traitement",
        "Automation rides" => "Automation",
        "Add warmth" => "Chaleur",
        "Add space" => "Espace",
        "Level pass" => "Réglage des niveaux",
        "Keep levels" => "Garder les niveaux",
        "Apply the chosen effects with the current fader levels" => "Appliquer les effets choisis aux niveaux actuels des faders",
        "Gain staging" => "Régler les gains",
        "Use ML Gain for insert headroom. Keep the existing fader positions" => "Utiliser ML Gain pour préserver la marge des inserts et garder la position des faders",
        "Gain + leveling" => "Gain + faders",
        "Gain-stage the stems and balance them with the Mixer faders" => "Ajuster le gain des pistes et les équilibrer avec les faders du mixeur",
        "Scanning tracks" => "Examen des pistes",
        "Analyzing tracks" => "Analyse des pistes",
        "Cancel" => "Annuler",
        "All inserts" => "Tous les inserts",
        "Vocal insert" => "Insert vocal",
        "Selected" => "Sélection",
        "Selected only" => "Sélection seule",
        "Clip range" => "Plage du clip",
        "Selection" => "Sélection",
        "Playlist selection" => "Sélection Playlist",
        "Whole song" => "Morceau entier",
        "Rescan" => "Réexaminer",
        "Rescan tracks" => "Réexaminer les pistes",
        "Focus" => "Priorité",
        "Outside selection" => "Hors sélection",
        "Excluded" => "Exclue",
        "Automatic" => "Automatique",
        "Stop recording before starting Mix It." => "Arrêtez l’enregistrement avant de lancer le mixage.",
        "Loop" => "Boucle",
        "Loop range" => "Zone en boucle",
        "Mix It accepts suggestions. Unknowns use General." => "Mixage automatique. Rôle général si inconnu.",
        "Focus and buses are optional." => "Priorité et bus facultatifs.",
        "Include an unlocked source that reaches Master. Buses are optional." => "Incluez une source déverrouillée reliée au Master. Les bus sont facultatifs.",
        "Include a selected insert or switch to All inserts." => "Incluez un insert sélectionné ou choisissez Tous les inserts.",
        "Whole song is active. Select a time range on the Playlist ruler before opening Mix Assistant." => "Morceau entier actif. Sélectionnez une plage sur la règle de la Playlist avant d’ouvrir l’assistant.",
        "Suggested" => "Suggéré",
        "No audio" => "Aucun signal",
        "Ready to preview" => "Prête à écouter",
        "FX only" => "Effets seuls",
        "Ready" => "Prête",
        "Confirmed" => "Confirmé",
        "Outside Master mix" => "Hors du mix Master",
        "Locked fader" => "Fader verrouillé",
        "Controlled fader" => "Fader piloté",
        "Track activity in the analysis range" => "Signal de la piste dans la plage analysée",
        "No audible output" => "Aucune sortie audible",
        "No stock effects" => "Aucun effet intégré",
        "Confirm roles" => "Confirmer les rôles",
        "Confirm suggested roles" => "Confirmer les rôles suggérés",
        "Prev" => "Préc.",
        "Next" => "Suiv.",
        "No assigned or configured Mixer tracks found." => "Aucune piste affectée ou configurée dans le mixeur.",
        "Route song sources to Mixer inserts, then rescan tracks." => "Affectez les sources aux inserts du mixeur, puis réexaminez les pistes.",
        "Choices changed - update the preview before applying." => "Les choix ont changé. Actualisez l’écoute avant d’appliquer.",
        "Choose a level pass or turn on an effect category." => "Choisissez un réglage de niveau ou activez une catégorie d’effets.",
        "Include the stems you want to gain-stage." => "Incluez les pistes dont vous souhaitez régler le gain.",
        "Include channels and confirm their roles. Focus is optional." => "Incluez les pistes et confirmez leurs rôles. La priorité est facultative.",
        "Before" => "Avant",
        "After" => "Après",
        "Stop" => "Arrêt",
        "Done" => "Terminé",
        "Apply levels" => "Appliquer",
        "Apply" => "Appliquer",
        "Mix Again" => "Remixer",
        "Update Preview" => "Actualiser l’écoute",
        "Mix It" => "Mixer",
        "Back" => "Retour",
        "Kept" => "Conservé",
        "On" => "Activé",
        "Existing settings preserved" => "Réglages existants conservés",
        "Click to include/exclude. Role changes restore suggestions. Tesla is a manual editor." => "Cliquez pour inclure ou exclure. Changer de rôle rétablit les suggestions. Tesla s’utilise manuellement.",
        "Choose a mix starting point" => "Choisir un point de départ pour le mix",
        "Genre - choose a starting point" => "Genre · choisir un point de départ",
        "Choose role" => "Choisir un rôle",
        "General track" => "Piste générique",
        "Lead vocal" => "Voix principale",
        "Backing vocals" => "Chœurs",
        "Drums" => "Batterie",
        "Snare" => "Caisse claire",
        "Snare top" => "Caisse claire dessus",
        "Snare bottom" => "Caisse claire dessous",
        "Acoustic guitar" => "Guitare acoustique",
        "Electric guitar" => "Guitare électrique",
        "Distorted guitar" => "Guitare saturée",
        "Lead" => "Instrument solo",
        "Pad" => "Nappe",
        "General bus" => "Bus générique",
        "Drum bus" => "Bus batterie",
        "Vocal bus" => "Bus voix",
        "Instrument bus" => "Bus instruments",
        "Bass bus" => "Bus basse",
        "Main mix bus" => "Bus principal",
        "FX return" => "Retour d’effets",
        "Balanced / no genre" => "Équilibré / sans genre",
        "Electronic / Dance" => "Électronique / Dance",
        "Acoustic / Folk" => "Acoustique / Folk",
        "Classical / Orchestral" => "Classique / Orchestral",
        "Measured correction with moderate dynamics control" => "Corrections ciblées et contrôle modéré de la dynamique",
        "Steady, forward vocals; firm bass and controlled dynamics" => "Voix présentes et stables, basse ferme et dynamique maîtrisée",
        "Present rap vocals; strong kick and bass; tight optional space" => "Voix rap présentes, kick et basse puissants, ambiance courte facultative",
        "Smooth vocal control; warm bass; softer optional ambience" => "Voix régulées en douceur, basse chaude, ambiance douce facultative",
        "Warm bass, gentle vocal leveling and room for expressive drum dynamics" => "Basse chaude, voix équilibrées en douceur et batterie expressive",
        "Keep drum attack; support guitars and an audible lead vocal" => "Préserver l’attaque de la batterie, soutenir les guitares et mettre en valeur la voix",
        "Firm vocal and bass control; keep drum attack in dense mixes" => "Maîtriser voix et basse, préserver l’attaque de la batterie dans les mix denses",
        "Prioritize kick and bass; preserve punch; controlled envelopes" => "Privilégier kick et basse, conserver l’impact et maîtriser les enveloppes",
        "Anchor the kick and sub; preserve attacks and keep the low end tight" => "Asseoir le kick et le sub, préserver les attaques et contrôler le grave",
        "Keep the lyric clear; moderate control and natural instruments" => "Privilégier l’intelligibilité des paroles, avec un contrôle modéré et des instruments naturels",
        "Gentle control and EQ; preserve performance dynamics" => "Traitement et égalisation doux pour préserver la dynamique du jeu",
        "Light corrective processing; retain the ensemble's dynamics" => "Correction légère pour préserver la dynamique de l’ensemble",
        "Minimal correction; preserve orchestral dynamic contrasts" => "Correction minimale pour préserver les contrastes de l’orchestre",
        "27 built-in references" => "27 références intégrées",
        "Finish the current take or render before opening Mix Assistant." => "Terminez la prise ou le rendu en cours avant d’ouvrir l’Assistant de mixage.",
        "Checking tracks and routing…" => "Vérification des pistes et du routage…",
        "Measuring selected Mixer range" => "Mesure de la plage sélectionnée dans le mixeur",
        "Analyzing Mixer audio" => "Analyse du signal du mixeur",
        "Listening to the fader balance before adding EQ" => "Écoute de l’équilibre des faders avant l’égalisation",
        "Measuring compression on louder vocal phrases" => "Mesure de la compression sur les phrases vocales les plus fortes",
        "Checking section level rides and kick/bass separation" => "Vérification des automations de niveau par section et de la séparation kick/basse",
        "Measuring insert levels before the faders" => "Mesure des niveaux des inserts avant les faders",
        "Checking the gain-staged tracks" => "Vérification des pistes après réglage du gain",
        "Measuring source track processing" => "Mesure du traitement des pistes sources",
        "Measuring included buses after source changes" => "Mesure des bus inclus après modification des sources",
        "Checking bus compression and recovery" => "Vérification de la compression et du relâchement des bus",
        "Checking peaks across the full analysis range" => "Vérification des crêtes sur toute la plage d’analyse",
        "Checking ML Gain against the proposed balance" => "Vérification de ML Gain avec l’équilibre proposé",
        "Checking a fader balance with the original effects" => "Vérification de l’équilibre des faders avec les effets d’origine",
        "Checking processing against the new fader balance" => "Vérification du traitement avec le nouvel équilibre des faders",
        "Preparing the review moment" => "Préparation du passage à vérifier",
        "The Mixer changed. Rescan tracks before mixing." => "Le mixeur a changé. Réexaminez les pistes avant de mixer.",
        "The project changed. Rescan tracks before mixing." => "Le projet a changé. Réexaminez les pistes avant de mixer.",
        "Include at least one track and confirm every included role." => "Incluez au moins une piste et confirmez le rôle de chaque piste incluse.",
        "A Mixer track returned invalid audio. Check its effects and try again." => "Une piste du mixeur a produit un signal invalide. Vérifiez ses effets et réessayez.",
        "An insert is sending invalid audio to the Master." => "Un insert envoie un signal invalide vers le Master.",
        "There is no audio in this range." => "Cette plage ne contient aucun signal audio.",
        "Mix analysis cancelled." => "Analyse du mix annulée.",
        "Analysis or preview cancelled." => "Analyse ou écoute annulée.",
        "Cancelling…" => "Annulation…",
        "The project changed. Analyze again." => "Le projet a changé. Relancez l’analyse.",
        "The project changed. Mix again before reviewing." => "Le projet a changé. Relancez le mix avant la vérification.",
        "The project changed. Analyze again before listening." => "Le projet a changé. Relancez l’analyse avant l’écoute.",
        "The project changed. Analyze again before applying." => "Le projet a changé. Relancez l’analyse avant d’appliquer.",
        "A track is locked. Analyze again." => "Une piste est verrouillée. Relancez l’analyse.",
        "No included tracks produced audio in this range. Try another range or change the selection." => "Aucune piste incluse ne produit de signal sur cette plage. Modifiez la plage ou la sélection.",
        "An audible A/B preview could not be made for this range. Try a different section." => "Impossible de produire une écoute A/B audible sur cette plage. Essayez un autre passage.",
        "Audio edits are still processing" => "Les modifications audio sont encore en cours de traitement",
        "Auto Vocal needs an audible clip routed to its own Mixer insert." => "Auto Vocal nécessite un clip audible affecté à son propre insert du mixeur.",
        "Mix Prep needs editable audio clips routed to the inserts in scope." => "La préparation du mix nécessite des clips audio modifiables affectés aux inserts sélectionnés.",
        "Included buses have a circular route. Exclude a bus to continue." => "Le routage des bus inclus forme une boucle. Excluez un bus pour continuer.",
        "Open this audio editor manually to record or edit audio." => "Ouvrez cet éditeur pour enregistrer ou modifier l’audio.",
        "This effect category is off in the mix setup" => "Cette catégorie d’effets est désactivée pour ce mix",
        "Track excluded or protected" => "Piste exclue ou protégée",
        "Mixer insert unavailable" => "Insert du mixeur indisponible",
        "Existing effect chain is bypassed; preserved" => "La chaîne d’effets existante reste désactivée",
        "Existing instance preserved, including its bypass state" => "L’instance existante et son état d’activation sont conservés",
        "Excluded in your effect choices" => "Exclu de votre sélection d’effets",
        "No automatic recipe for this role; choose a specific role or effect" => "Aucun traitement automatique pour ce rôle. Choisissez un rôle précis ou un effet.",
        "Dynamics already on this track or its bus route; automatic stacking skipped" => "Traitement dynamique déjà présent sur la piste ou son bus. Aucun effet dynamique ajouté.",
        "Stock effects" => "Effets intégrés",
        "Active" => "Niveau actif",
        "Peak" => "Crête",
        "No changes needed with these choices. Before and After match." => "Aucune modification nécessaire avec ces choix. Avant et Après sont identiques.",
        "Mixer effects are globally bypassed." => "Les effets du mixeur sont tous désactivés.",
        "A proposed processor silenced a track." => "Un des effets proposés a rendu une piste muette.",
        "ML Gain changed the level feeding a send." => "ML Gain a modifié le niveau d’un départ.",
        "Peak review removed the proposed processing." => "La vérification des crêtes a écarté le traitement proposé.",
        "Removed after peak/dynamics review" => "Écarté après vérification des crêtes et de la dynamique",
        "Context correction" => "Correction selon le contexte",
        "Another dynamics processor takes priority; click to choose compression" => "Un autre traitement dynamique est prioritaire. Cliquez pour choisir la compression.",
        "No measured tonal/masking correction needed; click for a gentle manual EQ" => "Aucune correction tonale nécessaire. Cliquez pour appliquer une égalisation légère.",
        "Not suggested for these measurements and role; click to include" => "Non suggéré pour ces mesures et ce rôle. Cliquez pour l’inclure.",
        "became inaudible" => "est devenue inaudible",
        "increased a Master output peak" => "a augmenté une crête à la sortie du Master",
        "made the Master output inaudible" => "a rendu la sortie Master inaudible",
        "increased overload before Master" => "a aggravé la surcharge avant le Master",
        _ => language.text(source),
    }
}

/// Render the variable parts of analysis notices in the selected language.
pub(super) fn diagnostic(source: &str) -> Cow<'_, str> {
    let label = text(source);
    if !french() || label != source {
        return Cow::Borrowed(label);
    }
    if let Some(reason) = source.strip_suffix(" Checking levels with the existing effects.") {
        return format!("{} Vérification des niveaux avec les effets existants.", text(reason)).into();
    }
    if let Some(reason) = source.strip_prefix("Original mix retained. Fader preview: ") {
        return format!("Mix d’origine conservé. Écoute avec les faders : {}", text(reason)).into();
    }
    if let Some((count, _)) = source.strip_prefix("Verified ").and_then(|line| line.split_once(" editable automation "))
        && let Ok(count) = count.parse::<usize>()
    {
        return if count == 1 {
            "Un clip d’automation modifiable a été vérifié sur la plage sélectionnée.".into()
        } else {
            format!("{count} clips d’automation modifiables ont été vérifiés sur la plage sélectionnée.").into()
        };
    }
    if let Some((track, _)) = source.strip_prefix("Track ").and_then(|line| line.split_once(" has ML Limiter expansion.")) {
        return format!("ML Limiter est en expansion sur la piste {track}. Vérifiez le ratio de compression ou annulez le mix précédent avant de relancer.").into();
    }
    if let Some((track_and_time, reason)) = source
        .strip_suffix(". Backed off proposed changes.")
        .and_then(|line| line.rsplit_once(" in range: "))
        && let Some((track, time)) = track_and_time.rsplit_once(" at ")
    {
        return format!("{track} à {time} : {}. Les modifications proposées ont été atténuées.", text(reason)).into();
    }
    Cow::Borrowed(label)
}
