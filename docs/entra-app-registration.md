# Create the Entra app registration (Microsoft 365 sign-in)

MailBridge signs in to Microsoft 365 like any desktop app: it opens your browser, you sign in, and it receives a token on
a loopback address. For that it needs an **application (client) ID** from an app registration in Microsoft Entra ID. It
is a *public client*: **no client secret** is created or used.

The registration is yours (one per organisation); no client ID is shipped with the project.

## Steps (Microsoft Entra admin center)

1. **Identity → Applications → App registrations → New registration.**
   * Name: `MailBridge`.
   * Supported account types: *Accounts in any organizational directory* (multitenant) so that the same registration works for
     every Microsoft 365 organisation that uses the app. Single tenant also works for a purely internal use.
   * Redirect URI: platform **Mobile and desktop applications** (public client), value `http://localhost`.
     Entra ignores the port for loopback redirects, so the random port MailBridge picks is accepted.
2. **Authentication → Advanced settings → Allow public client flows: Yes.**
3. **API permissions → Add a permission → Microsoft Graph → Delegated permissions**, add:
   `offline_access`, `User.Read`, `Mail.Send`, `Mail.Send.Shared`, `Mail.ReadWrite`, `Mail.ReadWrite.Shared`.
   If your tenant restricts user consent, an administrator must **Grant admin consent**.
4. Copy the **Application (client) ID** (and the **Directory (tenant) ID** if you prefer it over `organizations`).
5. In MailBridge: **Settings → Microsoft 365**, paste them, **Save**, then **Accounts → Se connecter à Microsoft 365**.

## Consent

* **Administrator consent.** Entra refuses user consent for new multitenant apps whose publisher is not *verified*
  ("Need admin approval"). In your own tenant, click *API permissions → Grant admin consent* once. For another organisation, an
  administrator opens the consent URL
  `https://login.microsoftonline.com/<tenant>/adminconsent?client_id=<client id>` and approves.
* To let end users consent themselves, verify the publisher (Microsoft Partner Network ID) in *Branding & properties*.

## Delegated and shared mailboxes

Sign in with the user who has the rights, then **Accounts → Boîtes déléguées ou partagées → add the mailbox address**.
MailBridge verifies it by reading its *Sent Items* folder. Typical errors:

| Message | Meaning / fix |
|---|---|
| Access denied (`ErrorAccessDenied`) | The user lacks **Full Access** (needed to read the folder and to archive a copy). |
| Send As / Send on Behalf permission missing | Grant **Send As** or **Send on Behalf** on the mailbox to the user (Exchange admin center or `Add-RecipientPermission`). |
| Mailbox or item not found | Wrong address, or the mailbox is not an Exchange Online mailbox. |
| Sign-in expired or revoked | Reconnect the account (token revoked, password changed, conditional access...). |

Sent items of **shared mailboxes**: by default Exchange stores messages sent *as* a shared mailbox in the **sender's**
Sent Items, not the shared mailbox's. To change this, an admin sets, per mailbox:

```powershell
Set-Mailbox shared@your-domain.example -MessageCopyForSentAsEnabled $true -MessageCopyForSendOnBehalfEnabled $true
```

(Check the current Microsoft documentation and **test with a real message**: behavior depends on the tenant and on the
send mode.)

## Least privilege

Delegated permissions only grant what the signed-in user can already do. To prevent the app from reaching other
mailboxes than intended, rely on Exchange permissions: give the user rights only on the mailboxes MailBridge should use.
