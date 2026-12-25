ML Studio Helper (Melli) - optional offline companion

Choose Help > ML Studio Helper (Melli), then Download and install. The Qwen3.5-0.8B UD-Q3_K_XL model is 492 MB, downloaded directly from Hugging Face.
The separate runtime adds about 175-245 MB depending on platform; allow 2 GB free space.
A download panel shows real progress, downloaded MB and Cancel download.
Run in background lets you work; reopen this Help entry to view progress again. Windows x64, Linux x64
(glibc 2.36 or later with a desktop/X11 or Wayland environment), and macOS 14+
(Apple Silicon or Intel) are supported. Python, Qt and llama.cpp are included.
Linux requires the host desktop libraries; Debian/Ubuntu packages include
libxcb-cursor0, libxkbcommon-x11-0, libegl1 and libopengl0.
GPU acceleration uses Vulkan on Windows/Linux and Metal on Mac; CPU fallback
is available. Performance depends on available memory, drivers and hardware.

Click Melli to load the model and chat about the DAW, music or everyday topics.
Her personality is witty, warm and confident. She cannot browse, hear a project,
operate the DAW, or promise accurate answers to every question. Exact DAW
answers use this build's guide. General conversation is model-generated.

Minus collapses the bubble while retaining the model. X closes Melli and unloads
it. DAW exit/crash and Settings > Visibility hiding the companion also stop it.
Animation is idle/blink, thinking and reply feedback, not speech or lip sync.
The overlay follows the main window and hides when it is minimized/unfocused;
on Wayland, the compositor may choose window placement instead.

The ... menu offers New chat, history, Guide source, Memory, Remove downloaded
Helper files, and Close. Removing files asks for confirmation in ML Studio and
preserves saved notes. Clear notes first if you want to remove those too.

Chats are not saved. Recent context is capped at 12 messages / 12000 characters;
each message is capped at 2400 and input at 700. New chat/exit clears recent
context, but useful self-disclosed notes persist across sessions. Saved memory
is one replace-in-place file capped at 16 KiB / 24 short notes, with a bounded
temporary file during writes. Lower-priority/older notes are displaced when full; this is not
perfect recall. Memory can be viewed, edited, disabled or forgotten in ... >
Memory. Disabling stops both learning and use without deleting existing notes.
Do not rely on automatic memory filtering to protect secrets.

Logs rotate at 64 KiB plus two backups; model output is discarded. Packages
replace the previous runtime; one shared model is reused across DAW updates.
Cancelled downloads use fixed temporary paths and are cleaned up on retry.
Projects, presets and user recordings are never package-cleanup targets.
Files live in the ML Studio user folder's Melli directory by default. The
existing Windows Development installation retains its E: product location.
ML_HELPER_INSTALL_ROOT can override storage for managed installations.

Artwork is the approved generated adult cyberpunk companion. Four poses are
rendered from assets/companion-polished.png; Barlow font is bundled under OFL.
License files for CPython, Qt/PySide/Shiboken, llama.cpp and Qwen are included.

Guide coverage and answer grounding (2 December 2026)
The application exports its embedded guide and live main-menu reference at
launch. It also supplies the matching Python companion and chat modules. The
downloaded Qt and inference runtime, local model and saved notes are reused.

The offline index searches every article chunk. Direct task and symptom
matches can supply documented procedures. Melli can compose an answer from
up to five passages within 7600 characters, with additional sources for
multi-part questions. She checks cited references, exact controls, shortcuts,
values and scope. If a draft fails those checks, she can quote the relevant
steps or ask for an observation. Select Guide source to read the passages.

A troubleshooting reply can follow the result the user reports, such as a
moving insert meter and a flat Master meter. A basic question can get a short
answer, while a complex workflow can use several steps. A user can ask to work
one step at a time. Input accepts up to 2400 characters. Product answers are
limited by the guide's coverage and the model's interpretation of the question.

Run packaging/expand-guide-reference.py after changing settings, control hints,
menus or declared plugin parameters; --check detects stale generated references.
Read docs/guide-maintenance.md for review scope and remaining coverage limitations.
With ML_HELPER_GUIDE pointing at the exported guide and TEMP on E:, run test_guide.py.
It checks practical questions plus the reported routing/recording/attachment
conversation, unsupported features, topic changes, new chats, links, prerequisites
and rejection of model-written extra advice. test_helper.py retains the
bounded-memory and real-model shutdown checks. Models are unchanged; no training.
