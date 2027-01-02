// Copyright (C) 2026 Michael Lane
// SPDX-License-Identifier: GPL-3.0-or-later
// This file is part of Lemon Studio: https://github.com/ItsAlphaNeon/Lemon-Studio

//! Presentation strings for the built-in interface languages. Action IDs and
//! user-provided names stay independent of the display language.

#[path = "language_functions.rs"]
mod functions;
#[path = "language_extra.rs"]
mod extra;
#[path = "language_catalog.rs"]
mod catalog;

pub const VISIBILITY: &str = "visible_interface-language";

/// Maps a BCP 47 or POSIX locale tag (for example `it-IT` or `pt_BR.UTF-8`) to its index in
/// `INTERFACE_LANGUAGE.choices` when supported.
pub fn choice_for_locale(tag: &str) -> Option<usize> {
    let base = tag.split(['.', '@']).next().unwrap_or(tag).trim();
    if base.is_empty() {
        return None;
    }
    let normalized = base.replace('_', "-").to_ascii_lowercase();
    let mut parts = normalized.split('-');
    let lang = parts.next()?;
    let rest: Vec<&str> = parts.collect();
    match lang {
        "en" => Some(0),
        "fr" => Some(1),
        "es" => Some(2),
        "de" => Some(3),
        "pt" => Some(4),
        "it" => Some(5),
        "ko" => Some(6),
        "ja" => Some(7),
        // The bundled Chinese translation is Simplified Chinese only.
        "zh" if !rest.iter().any(|p| matches!(*p, "hant" | "tw" | "hk" | "mo")) => Some(8),
        "ru" => Some(9),
        _ => None,
    }
}

/// First supported interface language among `tags` in preference order, else English (`0`).
pub fn choice_for_locales<'a>(tags: impl IntoIterator<Item = &'a str>) -> usize {
    tags.into_iter().find_map(choice_for_locale).unwrap_or(0)
}

/// Preferred UI languages reported by the operating system.
pub fn system_locales() -> Vec<String> {
    #[cfg(target_os = "macos")]
    {
        let locales = macos_preferred_languages();
        if !locales.is_empty() {
            return locales;
        }
    }
    #[cfg(windows)]
    {
        let locales = windows_preferred_languages();
        if !locales.is_empty() {
            return locales;
        }
    }
    env_locales()
}

fn env_locales() -> Vec<String> {
    let primary = ["LC_ALL", "LC_MESSAGES", "LANG"]
        .into_iter()
        .find_map(|key| std::env::var(key).ok().filter(|v| !v.is_empty()));
    let is_posix = primary.as_deref().is_some_and(|v| {
        let base = v.split(['.', '@']).next().unwrap_or(v);
        base == "C" || base == "POSIX"
    });
    let mut out = Vec::new();
    if !is_posix && let Ok(list) = std::env::var("LANGUAGE") {
        out.extend(list.split(':').filter(|s| !s.is_empty()).map(str::to_owned));
    }
    if let Some(locale) = primary {
        out.push(locale);
    }
    out
}

#[cfg(target_os = "macos")]
fn macos_preferred_languages() -> Vec<String> {
    use std::ffi::{c_char, c_void};
    type CFTypeRef = *const c_void;
    type CFArrayRef = *const c_void;
    type CFStringRef = *const c_void;
    type CFIndex = isize;
    const UTF8: u32 = 0x0800_0100;
    #[link(name = "CoreFoundation", kind = "framework")]
    unsafe extern "C" {
        fn CFLocaleCopyPreferredLanguages() -> CFArrayRef;
        fn CFArrayGetCount(array: CFArrayRef) -> CFIndex;
        fn CFArrayGetValueAtIndex(array: CFArrayRef, idx: CFIndex) -> CFTypeRef;
        fn CFGetTypeID(cf: CFTypeRef) -> usize;
        fn CFStringGetTypeID() -> usize;
        fn CFStringGetLength(string: CFStringRef) -> CFIndex;
        fn CFStringGetMaximumSizeForEncoding(length: CFIndex, encoding: u32) -> CFIndex;
        fn CFStringGetCString(string: CFStringRef, buffer: *mut c_char, buffer_size: CFIndex, encoding: u32) -> u8;
        fn CFRelease(cf: CFTypeRef);
    }
    // SAFETY: Core Foundation returns an owned array released before returning; each element is verified to be a
    // CFString before copying its UTF-8 bytes into a sized buffer.
    unsafe {
        let array = CFLocaleCopyPreferredLanguages();
        if array.is_null() {
            return Vec::new();
        }
        let string_type = CFStringGetTypeID();
        let count = CFArrayGetCount(array);
        let mut out = Vec::new();
        for idx in 0..count {
            let item = CFArrayGetValueAtIndex(array, idx);
            if item.is_null() || CFGetTypeID(item) != string_type {
                continue;
            }
            let len = CFStringGetLength(item);
            let max = CFStringGetMaximumSizeForEncoding(len, UTF8).saturating_add(1);
            if max <= 0 {
                continue;
            }
            let mut buf = vec![0u8; max as usize];
            if CFStringGetCString(item, buf.as_mut_ptr().cast(), max, UTF8) != 0 {
                let end = buf.iter().position(|&b| b == 0).unwrap_or(buf.len());
                if let Ok(tag) = std::str::from_utf8(&buf[..end]) && !tag.is_empty() {
                    out.push(tag.to_owned());
                }
            }
        }
        CFRelease(array);
        out
    }
}

#[cfg(windows)]
fn windows_preferred_languages() -> Vec<String> {
    const MUI_LANGUAGE_NAME: u32 = 0x8;
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetUserPreferredUILanguages(flags: u32, num_languages: *mut u32, buffer: *mut u16, buffer_len: *mut u32) -> i32;
    }
    // SAFETY: Two-step Win32 query: first call retrieves the UTF-16 multi-string length, second fills the allocated buffer.
    unsafe {
        let (mut count, mut len) = (0u32, 0u32);
        if GetUserPreferredUILanguages(MUI_LANGUAGE_NAME, &mut count, std::ptr::null_mut(), &mut len) == 0 || len == 0 {
            return Vec::new();
        }
        let mut buf = vec![0u16; len as usize];
        if GetUserPreferredUILanguages(MUI_LANGUAGE_NAME, &mut count, buf.as_mut_ptr(), &mut len) == 0 {
            return Vec::new();
        }
        buf.split(|&u| u == 0)
            .filter(|s| !s.is_empty())
            .map(String::from_utf16_lossy)
            .collect()
    }
}

#[derive(Clone, Copy)]
pub struct Language(usize);

impl Language {
    /// As `it`, in the order of `choice_for_locale`.
    pub fn tag(self) -> &'static str {
        ["en", "fr", "es", "de", "pt", "it", "ko", "ja", "zh", "ru"].get(self.0).copied().unwrap_or("en")
    }

    pub fn current() -> Self {
        Self(super::index(&super::INTERFACE_LANGUAGE))
    }

    pub fn french(self) -> bool { self.0 == 1 }
    pub fn italian(self) -> bool { self.0 == 5 }

    pub fn english(self) -> bool {
        self.0 == 0
    }

    pub fn text<'a>(self, source: &'a str) -> &'a str {
        if self.english() {
            return source;
        }
        let catalog_text = catalog::text(self.0, source);
        if catalog_text != source || self.0 >= 6 {
            return catalog_text;
        }
        // French, Spanish, German, Brazilian Portuguese, Italian.
        let translations = match source {
            "File" => ["Fichier", "Archivo", "Datei", "Arquivo", "File"],
            "Edit" => ["Édition", "Edición", "Bearbeiten", "Editar", "Modifica"],
            "Add" => ["Ajouter", "Añadir", "Hinzufügen", "Adicionar", "Aggiungi"],
            "Patterns" => ["Motifs", "Patrones", "Patterns", "Padrões", "Pattern"],
            "View" => ["Affichage", "Vista", "Ansicht", "Exibir", "Vista"],
            "Options" => ["Options", "Opciones", "Optionen", "Opções", "Opzioni"],
            "Tools" => ["Outils", "Herramientas", "Werkzeuge", "Ferramentas", "Strumenti"],
            "Help" => ["Aide", "Ayuda", "Hilfe", "Ajuda", "Aiuto"],
            "Settings" => ["Paramètres", "Ajustes", "Einstellungen", "Configurações", "Impostazioni"],
            "General" => ["Général", "General", "Allgemein", "Geral", "Generale"],
            "Language" => ["Langue", "Idioma", "Sprache", "Idioma", "Lingua"],
            "Interface language" => ["Langue de l’interface", "Idioma de la interfaz", "Oberflächensprache", "Idioma da interface", "Lingua dell’interfaccia"],
            "Note names" => ["Noms des notes", "Nombres de notas", "Notennamen", "Nomes das notas", "Nomi delle note"],
            "Black notes" => ["Touches noires", "Teclas negras", "Schwarze Tasten", "Teclas pretas", "Tasti neri"],
            "Theme" => ["Thème", "Tema", "Design", "Tema", "Tema"],
            "Project" => ["Projet", "Proyecto", "Projekt", "Projeto", "Progetto"],
            "Info" => ["Infos", "Info", "Info", "Info", "Info"],
            "Debug" => ["Débogage", "Depuración", "Debug", "Depuração", "Debug"],
            "About" => ["À propos", "Acerca de", "Über", "Sobre", "Informazioni"],
            "Visibility" => ["Visibilité", "Visibilidad", "Sichtbarkeit", "Visibilidade", "Visibilità"],
            "Menus" => ["Menus", "Menús", "Menüs", "Menus", "Menu"],
            "Controls" => ["Contrôles", "Controles", "Steuerung", "Controles", "Controlli"],
            "Plugins" => ["Plugins", "Plugins", "Plug-ins", "Plugins", "Plugin"],
            "Audio" => ["Audio", "Audio", "Audio", "Áudio", "Audio"],
            "Audio devices / mixer" => ["Périphériques audio / mixeur", "Dispositivos de audio / mezclador", "Audiogeräte / Mixer", "Dispositivos de áudio / mixer", "Dispositivi audio / mixer"],
            "Workspace and program settings" => ["Espace de travail et application", "Espacio de trabajo y aplicación", "Arbeitsbereich und Programmeinstellungen", "Área de trabalho e aplicativo", "Area di lavoro e applicazione"],
            "Channel Rack and Mixer" => ["Channel Rack et mixeur", "Channel Rack y mezclador", "Channel Rack und Mixer", "Channel Rack e mixer", "Channel Rack e mixer"],
            "Editing and automation" => ["Édition et automation", "Edición y automatización", "Bearbeitung und Automation", "Edição e automação", "Modifica e automazione"],
            "Samples and bouncing" => ["Échantillons et rendu", "Muestras y renderizado", "Samples und Bounce", "Amostras e renderização", "Campioni e bounce"],
            "Plugin windows" => ["Fenêtres de plugins", "Ventanas de plugins", "Plug-in-Fenster", "Janelas de plugins", "Finestre dei plugin"],
            "Startup and templates" => ["Démarrage et modèles", "Inicio y plantillas", "Start und Vorlagen", "Inicialização e modelos", "Avvio e modelli"],
            "Files & folders" => ["Fichiers et dossiers", "Archivos y carpetas", "Dateien und Ordner", "Arquivos e pastas", "File e cartelle"],
            "Plugin manager" => ["Gestionnaire de plugins", "Gestor de plugins", "Plug-in-Verwaltung", "Gerenciador de plugins", "Gestione plugin"],
            "Look and feel" => ["Apparence", "Apariencia", "Erscheinungsbild", "Aparência", "Aspetto"],
            "Current project" => ["Projet actuel", "Proyecto actual", "Aktuelles Projekt", "Projeto atual", "Progetto corrente"],
            "Project credits" => ["Crédits du projet", "Créditos del proyecto", "Projektmitwirkende", "Créditos do projeto", "Crediti del progetto"],
            "Debugging log" => ["Journal de débogage", "Registro de depuración", "Debug-Protokoll", "Registro de depuração", "Registro di debug"],
            "Workspace Visibility" => ["Visibilité de l’espace de travail", "Visibilidad del espacio de trabajo", "Sichtbarkeit im Arbeitsbereich", "Visibilidade da área de trabalho", "Visibilità dell’area di lavoro"],
            "Choose what to show" => ["Choisir les éléments à afficher", "Elegir qué mostrar", "Sichtbare Elemente auswählen", "Escolher o que mostrar", "Scegli cosa mostrare"],
            "Menu customization" => ["Personnalisation des menus", "Personalización de menús", "Menüs anpassen", "Personalização de menus", "Personalizzazione dei menu"],
            "Mouse and keyboard bindings" => ["Raccourcis souris et clavier", "Atajos de ratón y teclado", "Maus- und Tastaturbelegung", "Atalhos de mouse e teclado", "Scorciatoie di mouse e tastiera"],
            "Display" => ["Affichage", "Pantalla", "Anzeige", "Tela", "Schermo"],
            "Input" => ["Entrée", "Entrada", "Eingabe", "Entrada", "Ingresso"],
            "Undo history" => ["Historique d’annulation", "Historial de cambios", "Rückgängig-Verlauf", "Histórico de alterações", "Cronologia modifiche"],
            "Hints and warnings" => ["Conseils et avertissements", "Consejos y avisos", "Hinweise und Warnungen", "Dicas e avisos", "Suggerimenti e avvisi"],
            "System" => ["Système", "Sistema", "System", "Sistema", "Sistema"],
            "Updates" => ["Mises à jour", "Actualizaciones", "Updates", "Atualizações", "Aggiornamenti"],
            "Miscellaneous" => ["Divers", "Varios", "Sonstiges", "Diversos", "Varie"],
            "Advanced" => ["Avancé", "Avanzado", "Erweitert", "Avançado", "Avanzate"],
            "New" => ["Nouveau", "Nuevo", "Neu", "Novo", "Nuovo"],
            "Open" => ["Ouvrir", "Abrir", "Öffnen", "Abrir", "Apri"],
            "Open..." => ["Ouvrir...", "Abrir...", "Öffnen...", "Abrir...", "Apri..."],
            "Save" => ["Enregistrer", "Guardar", "Speichern", "Salvar", "Salva"],
            "Save as..." => ["Enregistrer sous...", "Guardar como...", "Speichern unter...", "Salvar como...", "Salva con nome..."],
            "Save new version" => ["Enregistrer une nouvelle version", "Guardar nueva versión", "Neue Version speichern", "Salvar nova versão", "Salva nuova versione"],
            "Recent projects" => ["Projets récents", "Proyectos recientes", "Letzte Projekte", "Projetos recentes", "Progetti recenti"],
            "Older projects" => ["Projets plus anciens", "Proyectos anteriores", "Ältere Projekte", "Projetos mais antigos", "Progetti precedenti"],
            "Import" => ["Importer", "Importar", "Importieren", "Importar", "Importa"],
            "Export" => ["Exporter", "Exportar", "Exportieren", "Exportar", "Esporta"],
            "Export audio" => ["Exporter l’audio", "Exportar audio", "Audio exportieren", "Exportar áudio", "Esporta audio"],
            "Exit" => ["Quitter", "Salir", "Beenden", "Sair", "Esci"],
            "Undo" => ["Annuler", "Deshacer", "Rückgängig", "Desfazer", "Annulla"],
            "Redo" => ["Rétablir", "Rehacer", "Wiederholen", "Refazer", "Ripristina"],
            "Cut" => ["Couper", "Cortar", "Ausschneiden", "Recortar", "Taglia"],
            "Copy" => ["Copier", "Copiar", "Kopieren", "Copiar", "Copia"],
            "Paste" => ["Coller", "Pegar", "Einfügen", "Colar", "Incolla"],
            "Delete" => ["Supprimer", "Eliminar", "Löschen", "Excluir", "Elimina"],
            "Select all" => ["Tout sélectionner", "Seleccionar todo", "Alles auswählen", "Selecionar tudo", "Seleziona tutto"],
            "Rename" => ["Renommer", "Renombrar", "Umbenennen", "Renomear", "Rinomina"],
            "Duplicate" => ["Dupliquer", "Duplicar", "Duplizieren", "Duplicar", "Duplica"],
            "Close" => ["Fermer", "Cerrar", "Schließen", "Fechar", "Chiudi"],
            "Playlist" => ["Playlist", "Lista de pistas", "Playlist", "Playlist", "Playlist"],
            "Piano roll" => ["Éditeur de notes", "Editor de notas", "Piano Roll", "Editor de notas", "Piano Roll"],
            "Piano Roll" => ["Éditeur de notes", "Editor de notas", "Piano Roll", "Editor de notas", "Piano Roll"],
            "Channel rack" => ["Rack de canaux", "Rack de canales", "Kanalrack", "Rack de canais", "Rack canali"],
            "Channel Rack" => ["Rack de canaux", "Rack de canales", "Kanalrack", "Rack de canais", "Rack canali"],
            "Mixer" => ["Mixeur", "Mezclador", "Mixer", "Mixer", "Mixer"],
            "Browser" => ["Navigateur", "Navegador", "Browser", "Navegador", "Browser"],
            "Plugin picker" => ["Sélecteur de plugins", "Selector de plugins", "Plug-in-Auswahl", "Seletor de plugins", "Selettore plugin"],
            "Project picker" => ["Sélecteur de projet", "Selector de proyecto", "Projektauswahl", "Seletor de projeto", "Selettore progetto"],
            "Arrangement" => ["Arrangement", "Arreglo", "Arrangement", "Arranjo", "Arrangiamento"],
            "Metronome" => ["Métronome", "Metrónomo", "Metronom", "Metrônomo", "Metronomo"],
            "Recording precount" => ["Décompte d’enregistrement", "Cuenta previa de grabación", "Vorzähler für Aufnahme", "Contagem para gravar", "Preconteggio registrazione"],
            "Start on input" => ["Démarrer à la réception d’un signal", "Iniciar al recibir señal", "Bei Eingangssignal starten", "Iniciar ao receber sinal", "Avvia al segnale in ingresso"],
            "Blend recorded notes" => ["Fusionner les notes enregistrées", "Combinar notas grabadas", "Aufgenommene Noten zusammenführen", "Mesclar notas gravadas", "Unisci note registrate"],
            "Loop record" => ["Enregistrer en boucle", "Grabar en bucle", "Loop-Aufnahme", "Gravar em loop", "Registra in loop"],
            "Follow playhead" => ["Suivre la tête de lecture", "Seguir el cursor de reproducción", "Abspielposition folgen", "Seguir o cursor de reprodução", "Segui il cursore di riproduzione"],
            "Audio settings" => ["Paramètres audio", "Ajustes de audio", "Audioeinstellungen", "Configurações de áudio", "Impostazioni audio"],
            "General settings" => ["Paramètres généraux", "Ajustes generales", "Allgemeine Einstellungen", "Configurações gerais", "Impostazioni generali"],
            "MIDI settings" => ["Paramètres MIDI", "Ajustes MIDI", "MIDI-Einstellungen", "Configurações MIDI", "Impostazioni MIDI"],
            "File settings" => ["Paramètres des fichiers", "Ajustes de archivos", "Dateieinstellungen", "Configurações de arquivos", "Impostazioni file"],
            "Theme settings" => ["Paramètres du thème", "Ajustes del tema", "Designeinstellungen", "Configurações do tema", "Impostazioni tema"],
            "Project general settings" => ["Paramètres du projet", "Ajustes del proyecto", "Projekteinstellungen", "Configurações do projeto", "Impostazioni progetto"],
            "Project info" => ["Infos du projet", "Información del proyecto", "Projektinformationen", "Informações do projeto", "Informazioni progetto"],
            "Play" => ["Lire", "Reproducir", "Wiedergabe", "Reproduzir", "Riproduci"],
            "Stop" => ["Arrêter", "Detener", "Stopp", "Parar", "Ferma"],
            "Record" => ["Enregistrer", "Grabar", "Aufnehmen", "Gravar", "Registra"],
            "Song" => ["Morceau", "Canción", "Song", "Música", "Brano"],
            "Pattern" => ["Motif", "Patrón", "Pattern", "Padrão", "Pattern"],
            "Main GUI scaling" => ["Échelle de l’interface", "Escala de la interfaz", "Oberflächenskalierung", "Escala da interface", "Scala dell’interfaccia"],
            "Animations" => ["Animations", "Animaciones", "Animationen", "Animações", "Animazioni"],
            "Smoothing" => ["Lissage", "Suavizado", "Glättung", "Suavização", "Smussatura"],
            "High visibility" => ["Visibilité élevée", "Alta visibilidad", "Hohe Sichtbarkeit", "Alta visibilidade", "Alta visibilità"],
            "Transparent menus" => ["Menus transparents", "Menús transparentes", "Transparente Menüs", "Menus transparentes", "Menu trasparenti"],
            "Small scrollbars in editors" => ["Petites barres de défilement", "Barras de desplazamiento pequeñas", "Kleine Bildlaufleisten in Editoren", "Barras de rolagem pequenas", "Barre di scorrimento piccole"],
            "Vertical scrolling speed" => ["Vitesse de défilement vertical", "Velocidad de desplazamiento vertical", "Vertikale Scrollgeschwindigkeit", "Velocidade de rolagem vertical", "Velocità di scorrimento verticale"],
            "Horizontal scrolling speed" => ["Vitesse de défilement horizontal", "Velocidad de desplazamiento horizontal", "Horizontale Scrollgeschwindigkeit", "Velocidade de rolagem horizontal", "Velocità di scorrimento orizzontale"],
            "Startup project" => ["Projet au démarrage", "Proyecto de inicio", "Startprojekt", "Projeto inicial", "Progetto all’avvio"],
            "Default template" => ["Modèle par défaut", "Plantilla predeterminada", "Standardvorlage", "Modelo padrão", "Modello predefinito"],
            "Silent startup" => ["Démarrage silencieux", "Inicio silencioso", "Lautloser Start", "Inicialização silenciosa", "Avvio silenzioso"],
            "Automatically check for updates" => ["Rechercher les mises à jour automatiquement", "Buscar actualizaciones automáticamente", "Automatisch nach Updates suchen", "Verificar atualizações automaticamente", "Cerca aggiornamenti automaticamente"],
            "Show startup splash screen" => ["Afficher l’écran de démarrage", "Mostrar la pantalla de inicio", "Startbildschirm anzeigen", "Mostrar tela de inicialização", "Mostra schermata iniziale"],
            "Workspace" => ["Espace de travail", "Espacio de trabajo", "Arbeitsbereich", "Área de trabalho", "Area di lavoro"],
            "Apply" => ["Appliquer", "Aplicar", "Anwenden", "Aplicar", "Applica"],
            "Yes" => ["Oui", "Sí", "Ja", "Sim", "Sì"],
            "No" => ["Non", "No", "Nein", "Não", "No"],
            "Cancel" => ["Annuler", "Cancelar", "Abbrechen", "Cancelar", "Annulla"],
            "Restore defaults" => ["Rétablir les valeurs par défaut", "Restaurar valores predeterminados", "Standardwerte wiederherstellen", "Restaurar padrões", "Ripristina predefiniti"],
            "Output device" => ["Périphérique de sortie", "Dispositivo de salida", "Ausgabegerät", "Dispositivo de saída", "Dispositivo di uscita"],
            "Sample rate" => ["Fréquence d’échantillonnage", "Frecuencia de muestreo", "Abtastrate", "Taxa de amostragem", "Frequenza di campionamento"],
            "Buffer length" => ["Taille du tampon", "Tamaño del búfer", "Puffergröße", "Tamanho do buffer", "Dimensione del buffer"],
            "Mode" => ["Mode", "Modo", "Modus", "Modo", "Modalità"],
            "Shared" => ["Partagé", "Compartido", "Geteilt", "Compartilhado", "Condivisa"],
            "Exclusive" => ["Exclusif", "Exclusivo", "Exklusiv", "Exclusivo", "Esclusiva"],
            "On" => ["Activé", "Activado", "An", "Ativado", "Attivo"],
            "Off" => ["Désactivé", "Desactivado", "Aus", "Desativado", "Disattivo"],
            "Export audio..." => ["Exporter l’audio...", "Exportar audio...", "Audio exportieren...", "Exportar áudio...", "Esporta audio..."],
            "Export MP3..." => ["Exporter en MP3...", "Exportar MP3...", "MP3 exportieren...", "Exportar MP3...", "Esporta MP3..."],
            "Export MIDI..." => ["Exporter en MIDI...", "Exportar MIDI...", "MIDI exportieren...", "Exportar MIDI...", "Esporta MIDI..."],
            "Export zipped project..." => ["Exporter le projet en ZIP...", "Exportar proyecto en ZIP...", "Projekt als ZIP exportieren...", "Exportar projeto em ZIP...", "Esporta progetto in ZIP..."],
            "New from template" => ["Nouveau à partir d’un modèle", "Nuevo desde plantilla", "Neu aus Vorlage", "Novo a partir de modelo", "Nuovo da modello"],
            "Save as template..." => ["Enregistrer comme modèle...", "Guardar como plantilla...", "Als Vorlage speichern...", "Salvar como modelo...", "Salva come modello..."],
            "Save to new project folder..." => ["Enregistrer dans un nouveau dossier...", "Guardar en una carpeta nueva...", "In neuem Projektordner speichern...", "Salvar em nova pasta de projeto...", "Salva in una nuova cartella..."],
            "Revert to last backup" => ["Revenir à la dernière sauvegarde", "Volver a la última copia de seguridad", "Letzte Sicherung wiederherstellen", "Restaurar último backup", "Ripristina ultimo backup"],
            "Windows" => ["Fenêtres", "Ventanas", "Fenster", "Janelas", "Finestre"],
            "Layout" => ["Disposition", "Diseño", "Anordnung", "Layout", "Disposizione"],
            "Close all windows" => ["Fermer toutes les fenêtres", "Cerrar todas las ventanas", "Alle Fenster schließen", "Fechar todas as janelas", "Chiudi tutte le finestre"],
            "Audio clip" => ["Clip audio", "Clip de audio", "Audioclip", "Clipe de áudio", "Clip audio"],
            "Automation clip" => ["Clip d’automation", "Clip de automatización", "Automationsclip", "Clipe de automação", "Clip di automazione"],
            "More plugins..." => ["Plus de plugins...", "Más plugins...", "Weitere Plug-ins...", "Mais plugins...", "Altri plugin..."],
            "Manage plugins" => ["Gérer les plugins", "Gestionar plugins", "Plug-ins verwalten", "Gerenciar plugins", "Gestisci plugin"],
            "Search" => ["Rechercher", "Buscar", "Suchen", "Pesquisar", "Cerca"],
            "User Guide" => ["Guide d’utilisation", "Guía de usuario", "Benutzerhandbuch", "Guia do usuário", "Guida utente"],
            "User guide" => ["Guide d’utilisation", "Guía de usuario", "Benutzerhandbuch", "Guia do usuário", "Guida utente"],
            "Workspace Visibility..." => ["Visibilité de l’espace…", "Visibilidad del espacio…", "Arbeitsbereich…", "Visibilidade da área…", "Visibilità area di lavoro…"],
            "Customize menus..." => ["Personnaliser les menus…", "Personalizar menús…", "Menüs anpassen…", "Personalizar menus…", "Personalizza menu…"],
            "Pop-ups scaling" => ["Échelle des fenêtres contextuelles", "Escala de ventanas emergentes", "Skalierung für Pop-ups", "Escala de janelas pop-up", "Scala delle finestre popup"],
            "Toolbars scaling" => ["Échelle des barres d’outils", "Escala de barras de herramientas", "Skalierung der Symbolleisten", "Escala das barras de ferramentas", "Scala delle barre degli strumenti"],
            "Transparent windows" => ["Fenêtres transparentes", "Ventanas transparentes", "Transparente Fenster", "Janelas transparentes", "Finestre trasparenti"],
            "Animation refresh rate" => ["Fréquence des animations", "Frecuencia de animación", "Bildrate für Animationen", "Taxa de atualização das animações", "Frequenza delle animazioni"],
            "Force refreshes" => ["Forcer l’actualisation", "Forzar actualización", "Aktualisierung erzwingen", "Forçar atualização", "Forza aggiornamento"],
            "Thick lines" => ["Lignes épaisses", "Líneas gruesas", "Dicke Linien", "Linhas grossas", "Linee spesse"],
            "Colorful waveforms" => ["Formes d’onde colorées", "Formas de onda en color", "Farbige Wellenformen", "Formas de onda coloridas", "Forme d’onda colorate"],
            "Optimize for" => ["Optimiser pour", "Optimizar para", "Optimieren für", "Otimizar para", "Ottimizza per"],
            "Multi-button mouse" => ["Souris à plusieurs boutons", "Ratón de varios botones", "Maus mit mehreren Tasten", "Mouse com vários botões", "Mouse con più pulsanti"],
            "Manage shortcuts" => ["Gérer les raccourcis", "Gestionar atajos", "Tastenkürzel verwalten", "Gerenciar atalhos", "Gestisci scorciatoie"],
            "Piano Roll zoom keys" => ["Touches de zoom de l’éditeur de notes", "Teclas de zoom del editor de notas", "Zoomtasten im Piano Roll", "Teclas de zoom do editor de notas", "Tasti di zoom dell’editor di note"],
            "Click-and-hold & special gesture functions" => ["Clic prolongé et gestes spéciaux", "Pulsación prolongada y gestos especiales", "Klick halten und Spezialgesten", "Clique longo e gestos especiais", "Clic prolungato e gesti speciali"],
            "Use both mouse buttons in step sequencer" => ["Utiliser les deux boutons dans le séquenceur pas à pas", "Usar ambos botones en el secuenciador por pasos", "Beide Maustasten im Step-Sequencer verwenden", "Usar ambos os botões no sequenciador de passos", "Usa entrambi i pulsanti nel sequencer a passi"],
            "Invert pencil buttons" => ["Inverser les boutons du crayon", "Invertir botones del lápiz", "Stifttasten umkehren", "Inverter botões do lápis", "Inverti pulsanti della matita"],
            "Define 1 inch / 2.54 cm or set display's PPI" => ["Définir 2,54 cm ou régler la densité de l’écran", "Definir 2,54 cm o ajustar la densidad de pantalla", "2,54 cm festlegen oder Bildschirm-PPI einstellen", "Definir 2,54 cm ou ajustar a densidade da tela", "Definisci 2,54 cm o imposta i PPI dello schermo"],
            _ => {
                let text = extra::text(self.0, source);
                let text = if text == source { catalog::own(self.0, source) } else { text };
                let text = if text == source { functions::text(self.0, source) } else { text };
                #[cfg(feature = "shots")]
                if text == source && self.0 == catalog::ITALIAN { missing(source); }
                return text;
            }
        };
        translations.get(self.0 - 1).copied().unwrap_or(source)
    }

    /// Translates a finished sentence, falling back to `{}` / `{name}` message templates when no exact entry matches.
    pub fn message<'a>(self, source: &'a str) -> std::borrow::Cow<'a, str> {
        if self.english() {
            return std::borrow::Cow::Borrowed(source);
        }
        let exact = self.text(source);
        if exact != source {
            return std::borrow::Cow::Borrowed(exact);
        }
        match catalog::format(self.0, source) {
            Some(text) => std::borrow::Cow::Owned(text),
            None => std::borrow::Cow::Borrowed(source),
        }
    }
}

/// For the developers (`--features shots`): with `AQUILA_WORDS` set, each phrase that has no Italian yet, once.
#[cfg(feature = "shots")]
fn missing(source: &str) {
    use std::sync::{Mutex, OnceLock};
    static SEEN: OnceLock<Option<Mutex<std::collections::BTreeSet<String>>>> = OnceLock::new();
    let Some(seen) = SEEN.get_or_init(|| std::env::var_os("AQUILA_WORDS").map(|_| Mutex::default())) else { return };
    if source.chars().filter(|c| c.is_alphabetic()).count() > 2 && seen.lock().unwrap().insert(source.to_owned()) {
        eprintln!("NO ITALIAN\t{}", source.replace('\n', "\\n"));
    }
}

#[cfg(test)]
mod deeper_tests {
    use super::*;
    #[test]
    fn stem_separation_speaks_italian() {
        use crate::stem_engine::Progress;
        let size = "Download the separation model (166 MB)?";
        let said = |p: Progress| p.told().unwrap().0;
        for words in [
            "Yes", "Separate", "Stem separation", "Stem separation...", "Vocals", "Lead voice", "Backing voices", "Drums", "Bass", "Guitar", "Everything else",
            "How many parts the song is taken apart into", "Divide it further", "Make it one track again", "Download and separate", "Best quality", "Cleaner parts, but it takes longer", "Back to the song", "It goes on by itself; the tracks appear when they are ready.",
            "Original", "Mute clip", "Mute track", "Do nothing", "Group Playlist tracks",
            "Assign to new Mixer tracks", "Limit CPU usage", size, "Preparing stem separation...",
            said(Progress::Downloading(0, 1)), said(Progress::Separating(0.0)), "Stopping stem separation...",
            "Your original sample is unchanged.", "Remove the old separation engine?", "The stems it made are kept.", "Remove", "Keep",
        ] {
            assert_ne!(Language(catalog::ITALIAN).text(words), words);
        }
    }

    #[test]
    fn language_files_static_commands_translate_but_names_remain_literal() {
        use crate::playlist::{PItem,Cmd};
        let item=PItem::new("Rename and color...",Cmd::Nothing);
        let custom=PItem::new(String::from("Rename and color..."),Cmd::Nothing);
        for i in 1..super::super::INTERFACE_LANGUAGE.choices.len() {
            let language=Language(i);
            assert_ne!(item.display_label(language),"Rename and color...");
            assert_eq!(custom.display_label(language),"Rename and color...");
            for label in ["Open menus on hover","Double-click resets faders and knobs","Load sample in new channel...","File name","Copy used samples to the project folder"] {
                assert_ne!(language.text(label),label,"missing translation for {label}, language {i}");
            }
            assert_eq!(language.text("My Project 01"),"My Project 01");
        }
        assert_eq!(Language(0).text("File name"),"File name");
        assert_eq!(Language(99).text("File name"),"File name");
    }

    #[test]
    fn italian_keeps_old_tables_first_then_uses_the_new_fallback_and_names_stay_literal() {
        let italian = Language(5);
        // Dalle tabelle che c'erano già.
        assert_eq!(italian.text("Tracks"), "Tracce");
        assert_eq!(italian.text("Track instruments"), "Strumenti della traccia");
        // Dalla nuova tabella, solo quando le vecchie non hanno la voce.
        assert_eq!(italian.text("Remove collection"), "Rimuovi raccolta");
        assert_eq!(italian.text("Tempo-synced LFO"), "LFO legato al tempo");
        assert_eq!(italian.text("Cannot open preview report: {e}"), "Impossibile aprire il report anteprime: {e}");
        assert_eq!(italian.text("Playlist regions cannot overlap."), "Le regioni Playlist non possono sovrapporsi.");
        // I nomi e i valori scritti dall'utente restano come sono.
        for literal in ["My Project 01", "My Theme.flstheme", "My Song.lmn"] {
            assert_eq!(italian.text(literal), literal);
        }
        assert_eq!(Language(0).text("Remove collection"), "Remove collection");
    }

    #[test]
    fn reference_match_words_translate_in_every_interface_language() {
        for words in [
            "Compare", "Match", "Amount", "Balance", "Width", "Loudness", "Minimum", "Linear",
            "Before", "After", "Reference", "Curve", "Latency", "samples", "Load / relink…",
            "Clear", "Your mix", "YOUR MIX", "REFERENCE RAW", "MATCH GAIN", "Measuring…",
            "The song is silent.", "The song is too short to measure.",
            "Load or relink reference song", "Ref trim", "Level match",
            "Start is past the end of this reference. Reduce Start.",
            "Play your mix for at least 0.4 s to establish the level match.",
            "Use last on Master • loudness match freezes while listening to Reference",
            "Monitoring only: offline exports always keep your mix. Files stay linked.",
            "Load a song, play your mix, then compare.", "Loading reference…",
            "Measure my mix", "Measure again", "Play the loudest part of your song.",
            "Measure your mix while its loudest part plays.", "Exports include the match, never the reference.",
            "Ready. Reference gain is capped using source peaks (-1 dBFS target).",
            "Missing file. Use Load / relink to locate the song.",
        ] {
            for i in 1..10 {
                assert_ne!(Language(i).text(words), words, "missing translation for {words}, language {i}");
            }
        }
    }

    /// Not GATE, DRIVE, Slot and the like: those are said in English at every mixing desk.
    #[test]
    fn modern_mixer_words_translate_in_every_interface_language() {
        for words in [
            "All FX", "ALL FX", "FX OFF", "OPEN", 
            "EQ On", "EQ Off", "Open EQ", "{count} tracks selected", 
            "HIGH", "MID", "LOW", "Hard", "Soft",
            "Tube", "Tape", "Listening", "Learn", "MONITORING", "Monitor only",
            "PHONES ON", "PHONES OFF", 
            "BUS / OUTPUT", "+ Add slot", "Collapse", "Expand", "Mix Assistant",
            "Insert Effects", "Click to choose headphones. Monitoring only; never exported.",
            "Choose headphones — searchable correction profiles for monitoring only",
        ] {
            // Musicians keep some studio loanwords in their own spelling in French, Spanish, German, Portuguese and
            // Italian; a row still translates them in the other interface languages.
            assert!(
                (1..9).any(|i| Language(i).text(words) != words),
                "missing translation for {words}"
            );
        }
    }

    #[test]
    fn system_locale_maps_supported_languages_in_preference_order() {
        for (tag, expected) in [
            ("en-US", Some(0)),
            ("en_GB.UTF-8", Some(0)),
            ("fr-FR", Some(1)),
            ("fr_CA@euro", Some(1)),
            ("es-ES", Some(2)),
            ("es-419", Some(2)),
            ("de-DE", Some(3)),
            ("pt-BR", Some(4)),
            ("pt_PT", Some(4)),
            ("it-IT", Some(5)),
            ("it_CH.UTF-8", Some(5)),
            ("ko-KR", Some(6)),
            ("ja-JP", Some(7)),
            ("zh-CN", Some(8)),
            ("zh-Hans-CN", Some(8)),
            ("zh-SG", Some(8)),
            ("zh", Some(8)),
            ("zh-TW", None),
            ("zh-HK", None),
            ("zh-Hant", None),
            ("ru-RU", Some(9)),
            ("pl-PL", None),
            ("C", None),
            ("POSIX", None),
            ("", None),
        ] {
            assert_eq!(choice_for_locale(tag), expected, "locale {tag}");
        }
        assert_eq!(choice_for_locales(["pl-PL", "it-IT", "en-US"]), 5);
        assert_eq!(choice_for_locales(["en-US", "it-IT"]), 0);
        assert_eq!(choice_for_locales(["zh-TW", "fr-FR"]), 1);
        assert_eq!(choice_for_locales(["pl-PL", "nl-NL"]), 0);
        assert_eq!(choice_for_locales(std::iter::empty::<&str>()), 0);
    }

    #[test]
    fn formatted_messages_match_translated_templates() {
        let italian = Language(catalog::ITALIAN);
        assert_eq!(italian.message("System: not available yet").as_ref(), "System: non ancora disponibile");
        assert_eq!(italian.text("Tool"), "Strumento");
        assert_eq!(italian.text("Move right"), "Sposta a destra");
        assert_eq!(italian.text("Freeze"), "Congela");
        assert_eq!(italian.text("Piano Roll"), "Piano Roll");
        assert_eq!(italian.message("Backup failed: disk full").as_ref(), "Backup fallito: disk full");
        assert_eq!(italian.message("Could not open song.flp: permission denied").as_ref(), "Impossibile aprire song.flp: permission denied");
        assert_eq!(italian.message("Audio input: USB Mic").as_ref(), "Ingresso audio: USB Mic");
        assert_eq!(italian.message("Skin: Studio").as_ref(), "Skin: Studio");
        assert_eq!(italian.message("My Project 01").as_ref(), "My Project 01");
        assert_eq!(Language(0).message("Backup failed: disk full").as_ref(), "Backup failed: disk full");
        for words in ["Count in on plain Play", "Shortcut profile", "Tools are in the Playlist and Piano Roll"] {
            for lang in 1..=9 {
                assert_ne!(Language(lang).text(words), words, "missing translation for {words} in lang {lang}");
            }
        }
    }
}
