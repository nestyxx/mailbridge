# Copie Exchange (« envoyer par Brevo, archiver dans Exchange »)

Option par profil : après une distribution **réussie** par Brevo (ou SMTP), déposer une copie du message dans le dossier
*Éléments envoyés* d'une boîte Exchange Online, **sans rien envoyer**.

## Garanties de conception

* La copie est une **étape distincte**, avec son propre statut (`pending → copying → done | failed`), ses propres tentatives et son
  propre délai d'attente. Elle ne démarre que lorsque la distribution est `sent`.
* Aucun chemin de code de l'étape de copie ne peut modifier le statut de la distribution : un échec de copie ne peut donc jamais
  provoquer un nouvel envoi du message (couvert par les tests unitaires de la base et du moteur d'envoi).
* Actions de l'historique : **Renvoyer au destinataire** (explicite, demande confirmation) et **Refaire seulement la copie**
  (ne touche jamais au destinataire).
* La copie conserve l'objet, l'expéditeur, les destinataires, le corps, les pièces jointes, l'**heure d'envoi** et le **Message-ID**
  d'origine.
* **Idempotente** : avant de créer la copie, MailBridge cherche le même Message-ID Internet dans le dossier. Un message déjà présent
  n'est pas dupliqué (vérifié sur un vrai locataire : refaire la copie d'un message laisse exactement une copie).

## Comment la copie est faite (Graph) — validé sur un vrai locataire

Un message créé dans un dossier **à partir de MIME** arrive toujours comme un **brouillon** (Outlook affiche le crayon) : Exchange
positionne le bit `MSGFLAG_UNSENT` et **ignore les changements ultérieurs** de `PidTagMessageFlags` (un `PATCH` répond 200 mais ne
change rien). Les propriétés étendues ne sont prises en compte **qu'à la création**, ce que permet la forme JSON. MailBridge
convertit donc le MIME vers le modèle JSON de Graph et crée le message en un seul appel :

`POST /users/{boîte}/mailFolders/sentitems/messages` avec l'objet, le corps (HTML de préférence), les destinataires, les pièces
jointes (en ligne, base64) et ces propriétés étendues :

| Propriété | Valeur | Pourquoi |
|---|---|---|
| `Integer 0x0E07` (`PidTagMessageFlags`) | `1025` (`0x401`), ou `1041` (`0x411`) avec pièces jointes | Même valeur qu'un vrai message envoyé : lu, sans le bit « non envoyé » |
| `SystemTime 0x0039` / `0x0E06` | heure d'envoi réelle | La copie affiche la vraie date, pas l'heure de la copie |
| `String 0x1035` (`PidTagInternetMessageId`) | Message-ID d'origine | Idempotence et regroupement des conversations |

Mesuré sur un locataire : un vrai message envoyé par Exchange a les indicateurs `1025` ; la copie a `1025`, `isDraft=false`, le bon
Message-ID et les bonnes dates ; avec une pièce jointe de 3 Mo, elle a `1041` et `hasAttachments=true`.

Droits nécessaires : *Contrôle total* sur la boîte cible pour l'utilisateur connecté, plus les portées déléguées
`Mail.ReadWrite` / `Mail.ReadWrite.Shared`.

### Limites

* Les pièces jointes voyagent dans la requête JSON : 4 Mo de pièces jointes ont été acceptés ; des messages beaucoup plus gros peuvent
  être refusés par Graph (l'historique affiche alors l'erreur de Graph sur l'étape de copie, et la distribution n'est pas affectée).
* Les destinataires en `Bcc` ne figurent pas dans le MIME envoyé par Sage ; ils ne sont donc pas non plus dans la copie.
* Les copies faites par la première version de cette fonction (import MIME) sont des brouillons : refaire la copie d'un tel message
  remplace le brouillon par un vrai message envoyé.

### Plan B si le comportement d'Exchange change un jour

Un `APPEND` IMAP dans le dossier `Éléments envoyés` avec XOAUTH2. Il faudrait activer IMAP sur la boîte
(`Set-CASMailbox -ImapEnabled $true`), la portée déléguée `IMAP.AccessAsUser.All` (API Office 365 Exchange Online, pas Graph), et
que le propriétaire de la boîte (ou un utilisateur avec Contrôle total, avec la forme d'identifiant `utilisateur\partagee`) s'authentifie.
Le déroulement ne changerait pas : il suffirait d'une autre implémentation de `Archiver`.
