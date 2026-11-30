# Changelog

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
