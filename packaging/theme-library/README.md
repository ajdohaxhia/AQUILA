# ML Studio shared themes

The native browser uses HTTPS POST at https://michaellanemusic.de/lemon-studio/themes/api.php. Deploy only api.php to the themes directory of the existing site. PHP 8.1+ and PDO SQLite are required. The server creates ml-theme-library-private/themes.sqlite beside the document root. Preserve this private directory during deployments. Do not distribute the database, its salt or profile keys.

## Sharing and removal

A profile creates a 32-byte random theme-owner.key on its first share. The service receives the key over HTTPS and stores a hash. The list response marks only the caller's own items for removal. A display name is public, self-entered and unverified. Keep the profile key private across upgrades. Losing this key loses self-service removal. An operator can remove an abusive entry by numeric id in the private SQLite database after verifying the entry and backing up the database. Removal cannot recall downloaded copies.

The list contains only identifiers, names, RGB preview colors and an ownership flag. A theme body is fetched only on Apply theme. Limits are 48 KiB per theme, 1,000 entries, 120 requests per minute per network, 12 new shares per day per profile and 30 per network. Rate records use a keyed network hash. Web hosting logs may retain IP addresses. Sharing an identical item twice is idempotent. A different item under an existing name in the same profile requires a new name.

## Updating the editor

Schema 1 starts with MLStudioThemeVersion=1 and MLStudioExportSkin. Keep option identifiers stable and supply defaults for missing properties. Add optional color and style keys without changing existing meanings. The app skips unsupported visual options, rejects unsafe input, and refuses newer major versions before writing. Migrate renamed or reinterpreted options explicitly before changing the version. Keep older data readable. Do not allow arbitrary file keys, asset paths, wallpaper, font data or mixer images into the transport. Keep server checkTheme and the two native allowlists in shared_themes and advanced_theme aligned.

Run shared_theme_portability_and_privacy against all built-in presets and shared_theme_compatibility_and_interrupted_download on every editor change, plus share_theme_prompt_keyboard_cancel_and_visibility. The ignored shared_theme_hosted_roundtrip requires explicit ML_TEST_THEME_SERVICE=1, isolated temporary and user directories and permission to exercise the online service. It uploads a synthetic entry, uses it in a second profile, checks Undo and Redo and removes the entry. Verify cleanup independently if interrupted.
