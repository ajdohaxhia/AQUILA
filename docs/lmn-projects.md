# AQUILA projects (.lmn)

AQUILA saves its own projects with the `.lmn` extension (`project_files::EXT`).
It opens `.lmn`, Lemon Studio's `.lemon`, ML Studio 1.2's `.mls`, and supported
FL Studio `.flp` files (`PROJECT_EXTS` in `crates/os-app/src/project_files.rs:118-133`).
An opened `.mls` or `.lemon` keeps its own extension when Save writes it in
place; an FLP is never overwritten. Opening a `.zip` is also accepted and
unzips the package before opening the project inside it
(`crates/os-app/src/app.rs:2599-2602,2716-2747,3791-3802`).

New projects, Save As, Save New Version, saves to a new project folder, new
templates, autosave backups and the project inside an exported ZIP all use
`.lmn`. Save As proposes a `.lmn` name (`app.rs:2737-2747`); Save New Version
creates the next free `name_2.lmn`, `name_3.lmn`, … and skips a number already
used by a `.lmn`, `.lemon`, `.mls` or `.flp` project (`app.rs:3805-3819`).
Save updates an existing `.lmn` (and, in place, an existing `.lemon` or `.mls`)
without renaming it. Save on an opened FLP instead asks for a new `.lmn` file,
leaving the original untouched (`app.rs:18297-18341`). Unused-sample cleanup
and the shared-folder check protect project files with all four extensions
(`project_files.rs:146-164`).

Backup recovery recognises `.lmn`, `.lemon`, `.mls` and `.flp`; new autosaves
and overwritten copies are named `.lmn` (`crates/os-app/src/backup.rs:97-118`).
Template discovery prefers `.lmn`, then falls back to `.lemon`, `.mls` or
`.flp`; new templates are written as `.lmn`
(`crates/os-app/src/templates.rs:122-127`, `project_files.rs:63-75`).
Zipped projects and live-collaboration packages put a `.lmn` project at their
top (`crates/os-app/src/zipped.rs:261-289`), and the collaboration unpacker
accepts every recognised project extension (`zipped.rs:291-313`).

On Windows the installer registers `.lmn` under `LemonStudio.LmnProject` in
Open With, and makes it the default only when no `.lmn` default already exists
(`packaging/windows/LemonStudio.nsi:67-75`). Settings > General > System can
set and remove the per-user association for `.lmn` and `.lemon`
(`crates/os-app/src/file_assoc.rs:123-161`). It does not register `.mls`.
The macOS bundle advertises `.mls`, `.lmn` and `.flp`
(`tools/bundle-app/src/main.rs:140-154`); it does not advertise `.lemon`.
The supplied Linux desktop entry has no `MimeType` and registers no file
association; it is an application launcher (`crates/os-app/assets/lemonstudio.desktop:1-11`).
