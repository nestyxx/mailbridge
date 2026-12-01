# Changelog

## [0.4.2] - 2026-12-01

### Added
- "Choisir le mot de passe": the local SMTP password of a profile can be typed by hand (8 characters minimum), so that several computers sharing the same Sage configuration use the same login and password. Documented in docs/sage-setup.md.

## [0.4.1] - 2026-11-30

### Fixed
- Brevo statuses: the background refresh asked too often (every 2 minutes for each message, including those already read) and could hit Brevo's API rate limit, showing a red banner. Lookups now slow down with the age of a message (2 min, 5 min, 30 min, 3 h), read messages are checked at most every 30 minutes for a day, and a rate limit pauses the refresh for 15 minutes without any alarm.

## [0.4.0] - 2026-11-30

### Added
- First-launch assistant (account, profile, software connected, first message) with live progress, and an illustrated empty state.
- Profile templates: Sage 50, scanner or copier, ERP, Microsoft 365 mailbox, empty profile.
- Message size limit per provider (Brevo 20 MB, Microsoft 365 35 MB): the software gets an immediate, explicit `552` instead of a late silent failure.
- Quota alerts at 80 % and 100 % of a profile's 24-hour limit (desktop notification, once per level).
- Optional morning summary notification of the last 24 hours.
- History: period and distribution filters, "clear filters", message timeline ("Parcours"), compact density, keyboard shortcuts (`/`, arrows or `j`/`k`, `Esc`).
- Test message: the result (sent, archived, delivered, read) is shown live in the profile panel; the test address is remembered.
- Tray icon shows the number of failures to check.
- Settings: summary options, keyboard shortcuts, "Soutenir le projet" (Ko-fi, GitHub).
- Demo mode `?demo=vide` and `?demo=profil` to review the first-launch screens.

## [0.3.3] - 2026-11-30

### Added
- History: "Distribution" column (Brevo events: Distribué, Lu, Lu, lien cliqué, Rebond, ...) with a coloured dot, also in the message detail.
- Styled tooltips (dark theme included) instead of the native Windows ones.
- Issue templates, secret scanning and private vulnerability reporting on the repository.

### Changed
- Opening the Profils page selects the first profile.
- Brevo statuses keep being refreshed after an open (every 2 minutes, for 3 days), so a later click is recorded.
- The menu entries no longer show a tooltip when the menu is expanded.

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
