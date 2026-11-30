# Exchange copy ("send through Brevo, archive in Exchange")

Per-profile option: after a **successful** delivery through Brevo (or SMTP), put a copy of the message in the *Sent Items*
folder of an Exchange Online mailbox, **without sending anything**.

## Design guarantees

* The copy is a **separate stage** with its own status (`pending → copying → done | failed`), its own attempts and its own
  back-off. It only starts when delivery is `sent`.
* No code path of the copy stage can change the delivery status, so a copy failure can never cause the message to be sent
  again (covered by unit tests of the store and of the worker).
* History actions: **Renvoyer au destinataire** (explicit, asks for confirmation) and **Refaire seulement la copie**
  (never touches the recipient).
* The copy keeps the original subject, sender, recipients, body, attachments, **send time** and **Message-ID**.
* **Idempotent**: before creating the copy, MailBridge looks for the same Internet Message-ID in the folder. A message already
  there is not duplicated (verified on a real tenant: redoing the copy of a message leaves exactly one copy).

## How the copy is made (Graph) — validated on a real tenant

A message created in a folder **from MIME** always arrives as a **draft** (Outlook shows the pencil icon): Exchange sets the
`MSGFLAG_UNSENT` bit, and it **ignores later changes** of `PidTagMessageFlags` (a `PATCH` answers 200 but changes nothing).
Extended properties are only honoured **at creation**, which the JSON form allows. So MailBridge converts the MIME to the Graph
JSON model and creates the message in one call:

`POST /users/{mailbox}/mailFolders/sentitems/messages` with the subject, body (HTML preferred), recipients, attachments
(inline, base64) and these extended properties:

| Property | Value | Why |
|---|---|---|
| `Integer 0x0E07` (`PidTagMessageFlags`) | `1025` (`0x401`), or `1041` (`0x411`) with attachments | Same value as a real sent message: read, no "unsent" bit |
| `SystemTime 0x0039` / `0x0E06` | actual send time | The copy shows the real date, not the copy time |
| `String 0x1035` (`PidTagInternetMessageId`) | original Message-ID | Idempotence and threading |

Measured on a tenant: a real message sent by Exchange has flags `1025`; the copy has `1025`, `isDraft=false`, the right
Message-ID and dates; with a 3 MB attachment it has `1041` and `hasAttachments=true`.

Required rights: *Full Access* to the target mailbox for the signed-in user, plus the delegated scopes
`Mail.ReadWrite` / `Mail.ReadWrite.Shared`.

### Limits

* Attachments travel inside the JSON request: 4 MB of attachment was accepted; much larger messages may be refused by Graph
  (the history then shows the Graph error on the copy stage, and the delivery is unaffected).
* `Bcc` recipients are not present in the MIME Sage sends, so they are not in the copy either.
* Copies made by the first version of this feature (MIME import) are drafts: redoing the copy of such a message replaces the
  draft by a proper sent message.

### Fallback if Exchange behaviour ever changes

IMAP `APPEND` to the `Sent Items` folder using XOAUTH2. It would require IMAP enabled on the mailbox
(`Set-CASMailbox -ImapEnabled $true`), the delegated scope `IMAP.AccessAsUser.All` (Office 365 Exchange Online API, not Graph),
and the mailbox owner (or a user with Full Access, using the `user\shared` login form) to authenticate. The pipeline would not
change: it only needs another `Archiver` implementation.
