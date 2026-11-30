# Releasing and automatic updates

MailBridge updates itself like the other Arobase apps: 20 seconds after launch, then every 4 hours, it asks GitHub for
`latest.json`. A newer **signed** package is offered in a banner ("Version X disponible") and installed with one click; the app
restarts by itself. The package is checked against the public key in `src-tauri/tauri.conf.json`: anything not signed with our
key is refused.

## Pieces

| Piece | Where |
|---|---|
| Update signing key (private) | outside the repository (`_secrets/mailbridge-updater.key`). **Never commit it, never lose it**: without it installed apps can no longer be updated. |
| Public key and update URL | `src-tauri/tauri.conf.json` → `plugins.updater` |
| Windows code signing (SmartScreen) | `scripts/signer.ps1`, called by `bundle.windows.signCommand`: Azure Artifact Signing through signtool. Configuration outside the repository (`_secrets/azure-signing.json` / `.env`); without it the files are left unsigned and the build goes on. |
| Official build and publication | `_deploy/publier_mailbridge.py` (outside this repository) |
| Test builds on GitHub | `Build installer` workflow (Actions tab): unsigned installers, to check that the build works on a clean machine |

## Publishing a version

1. Raise the version in `package.json`, `Cargo.toml` and `src-tauri/tauri.conf.json` (the same number).
2. Commit and push.
3. `python _deploy/publier_mailbridge.py "Release notes"`: builds (executables and installer signed with the code-signing
   certificate, update package signed with the update key), then creates the GitHub release `vX.Y.Z` with the installer and
   `latest.json` attached.
4. Installed apps offer the update within 4 hours (or at once with *Réglages → Rechercher une mise à jour*).

## Update endpoint

`tauri.conf.json` has a single endpoint, independent of any other server:
`https://github.com/nestyxx/mailbridge/releases/latest/download/latest.json` (the `latest.json` of the newest release; its
`url` points to the installer of the same release).

If it does not answer, the app simply stays on its version (the settings page then says the update server cannot be reached).
