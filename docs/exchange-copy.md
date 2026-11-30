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
* The copy keeps the original raw MIME (headers, `Date`, sender, recipients) and the actual send time.
* **Idempotent**: before creating the copy, MailBridge looks for the same `Message-ID` in the folder. A message already
  there is not duplicated; a draft left by an interrupted attempt is completed instead of recreated.

## How the copy is made (Graph)

1. `POST /users/{mailbox}/mailFolders/sentitems/messages` with the raw MIME (base64, `text/plain`): the message is created
   in Sent Items, as a **draft**.
2. `PATCH` of the extended property `Integer 0x0E07` (`PidTagMessageFlags`) to `1` (read, not unsent): the message stops
   being a draft and shows up as a normal sent message.
3. Best effort `PATCH` of `SystemTime 0x0039` and `0x0E06` (client submit / delivery time) to the original send time.

Required rights: *Full Access* to the target mailbox for the signed-in user, plus the delegated scopes
`Mail.ReadWrite` / `Mail.ReadWrite.Shared`.

## To verify with a real tenant (not yet done)

* That step 2 is accepted on a message created from MIME and really clears the draft state in Outlook / OWA
  (message not in *Drafts*, shown as sent, not editable).
* That step 3 changes the date shown in the folder (some properties may be read-only for the service).
* Behavior on a **shared** mailbox and on an **archive-enabled** mailbox.

If the result is not clean, the fallback is **IMAP `APPEND`** to the `Sent Items` folder using XOAUTH2. It would require:
IMAP enabled on the mailbox (`Set-CASMailbox -ImapEnabled $true`), the delegated scope
`IMAP.AccessAsUser.All` (Office 365 Exchange Online API, not Graph), and the mailbox owner (or a user with Full Access,
using the `user\shared` login form) to authenticate. The pipeline would not change: it only needs another `Archiver`
implementation.
