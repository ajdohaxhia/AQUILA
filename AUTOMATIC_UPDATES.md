# ML Studio program updates

ML Studio checks the signed feed at startup and every six hours when automatic checks are enabled. The toolbar, **Help > About**, and **Settings > General > Updates** share the same control. A new release shows **New update available** and **Click to update**. Automatic download is a per-profile opt-in.

The progress bar measures bytes across the complete signed payload. Downloads stream into temporary files. Each file must match its signed length and SHA-256 before staging. A retry in the same session reuses completed, verified files. A stalled connection times out. A transfer that continues to deliver data can take longer than two minutes.

After verification, **Click to restart** installs the update. Stop playback or recording first. The usual save prompt protects open work and Cancel keeps the project open. A normal close can also install a verified download. On Windows, use the explicit restart action if the installation folder requires elevation.

**Details / retry** shows whether checking or downloading failed, the available error detail, and actions to retry or open the official download page. Windows stores diagnostics in `%LOCALAPPDATA%/ML Studio/Updates`. The current release and the numeric build appear in Help > About.

## Installation and recovery

The app authenticates the signed manifest with its pinned Ed25519 key and requires a newer release for the installed platform. The helper waits for the running app to exit, verifies the staged files again, and replaces the known application files. The Windows and Linux payloads include the executable, matching source archive, licence and third-party notices. On macOS, the helper verifies the replacement app bundle signature before swapping the bundle into place.

Windows and Linux retain rollback directories beside the app. A failed file replacement attempts rollback. Power loss during a multi-file replacement can leave mixed resource versions. On the next launch, the app reports the helper result. The maintenance pass retains the two newest recognized rollback backups.

## Release preparation

Use the four-platform release coordinator and its package, signature, installation and live-feed checks. The release procedure is in [the publishing workflow](packaging/workflow/WORKFLOW.md).
