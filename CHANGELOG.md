# Changelog

## [0.3.2] - 2026-11-30

### Changed
- Windows installer in the Arobase style (header and side panel with the logo, installer icon), like the other apps.
- The installer stops a running MailBridge before updating or uninstalling, and refreshes the icons afterwards.

## [0.3.1] - 2026-11-30

### Fixed
- Sage 50 failed with "Envoi d'e-mail impossible" (`250-AUTH PLAIN LOGIN`, `250-SIZE ...` shown as the error): clients that read one reply per read() got only part of the multi-line EHLO reply. Every reply, multi-line ones included, now leaves in a single write.

## [0.3.0] - 2026-11-30

### Added
- "Tester la connexion" button in the profile editor (authenticates to the provider and checks the archive mailbox, sends nothing).
- Optional listening on the local network (private addresses only), with a network certificate authority bound to the computer name and addresses, exportable.
- Per-profile limit of messages per 24 hours (excess messages wait and leave automatically).
- Per-profile systematic hidden copy (Bcc).
- Windows code signing of the executables and installer (Azure Artifact Signing).

### Changed
- Automatic updates now come only from the GitHub releases of the repository.
- The repository is public; MIT licence; README with screenshots.

### Fixed
- React warning (missing key) in the profile setup panel.
