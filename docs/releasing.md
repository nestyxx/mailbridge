# Releasing and automatic updates

MailBridge updates itself like the other Arobase apps: 20 seconds after launch, then every 4 hours, it asks an update server for
`latest.json`. A newer **signed** package is offered in a banner ("Version X disponible") and installed with one click; the app
restarts by itself. The package is checked against the public key in `src-tauri/tauri.conf.json`: anything not signed with our
key is refused.

## Pieces

| Piece | Where |
|---|---|
| Signing key (private) | outside the repository, next to the other Arobase update keys (`_secrets/mailbridge-updater.key`). **Never commit it, never lose it**: without it installed apps can no longer be updated. |
| Public key and update URLs | `src-tauri/tauri.conf.json` → `plugins.updater` |
| Official build, signature and publication | `_deploy/publier_mailbridge.py` (next to `publier_softphone.py`, outside this repository) |
| Test builds on GitHub | `Build installer` workflow (Actions tab): unsigned installers, to check that the build works on a clean machine |

## Publishing a version

1. Raise the version in `package.json`, `src-tauri/Cargo.toml` and `src-tauri/tauri.conf.json` (the same number).
2. Commit and push.
3. `python _deploy/publier_mailbridge.py "Release notes"`: builds with the signing key, uploads the installer and `latest.json` to
   the update server, then creates the GitHub release `vX.Y.Z` with the signed installer attached.
4. Installed apps offer the update within 4 hours (or at once with *Réglages → Rechercher une mise à jour*).

## Update endpoints

`tauri.conf.json` lists two endpoints, tried in order:

1. the Arobase portal (`/mailbridge/maj/latest.json`), the one actually used while the repository is private;
2. the GitHub release (`releases/latest/download/latest.json`), which only works if the repository is public.

If no endpoint answers, the app simply stays on its version (the settings page then says the update server cannot be reached).
