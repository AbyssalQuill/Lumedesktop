# lume-config

Crash-safe JSON settings files: `save` writes a temp file, keeps a `.bak`
and renames; `load` falls back to the backup and moves unreadable files
aside as `.corrupt`. Same scheme as the original's dock settings.

Types stored with it should use `#[serde(default)]` and must not deny
unknown fields, so newer files never wipe an older version's settings.
