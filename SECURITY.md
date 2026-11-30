# Security policy

## Design

* The SMTP server listens on `127.0.0.1` only. Authentication is mandatory; the login selects the sending profile.
  Plain authentication is only offered over TLS or from a loopback peer.
* Secrets (local SMTP passwords, SMTP keys, API keys, OAuth refresh tokens) are stored in Windows Credential Manager.
  The database only holds references. Secrets are never written to logs, diagnostics or the history.
* Logs and diagnostics never contain message content, attachments, passwords or full addresses.
* The local CA is restricted by **name constraints** to `localhost`, `127.0.0.1` and `::1`. Its private key is a file in the
  app data folder (`tls\ca.key.pem`): protect that folder like any user profile data.
* Microsoft 365 sign-in uses the authorization code flow with PKCE and a loopback redirect; the `state` is verified.
* No telemetry, no network access other than the providers you configure.

## Reporting a vulnerability

Please do not open a public issue. Use GitHub's private vulnerability reporting ("Security" tab of the repository) once the
repository is published, with a description and reproduction steps. Do not include real customer data.
