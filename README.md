<p align="center"><img src="branding/icone.svg" alt="MailBridge" width="112" height="112"></p>

<h1 align="center">MailBridge</h1>

<p align="center"><strong>Un serveur SMTP local qui fait passer les e-mails de vos logiciels (Sage 50, ERP, scanner…) par Microsoft 365, Brevo ou n'importe quel relais SMTP.</strong></p>

<p align="center">
  <a href="https://github.com/nestyxx/mailbridge/releases/latest"><img alt="Dernière version" src="https://img.shields.io/github/v/release/nestyxx/mailbridge?label=version&color=E8543F"></a>
  <a href="https://github.com/nestyxx/mailbridge/actions/workflows/ci.yml"><img alt="CI" src="https://img.shields.io/github/actions/workflow/status/nestyxx/mailbridge/ci.yml?branch=main&label=tests"></a>
  <a href="LICENSE"><img alt="Licence MIT" src="https://img.shields.io/badge/licence-MIT-E8543F"></a>
  <img alt="Windows" src="https://img.shields.io/badge/Windows-10%20%2F%2011-E8543F">
  <a href="https://ko-fi.com/nestyx"><img alt="Offrir un café sur Ko-fi" src="https://img.shields.io/badge/Ko--fi-offrir%20un%20caf%C3%A9-ff5e5b?logo=kofi&logoColor=white"></a>
</p>

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/captures/historique-sombre.png">
    <img alt="Historique des envois : tuiles de synthèse, statut d'envoi et de copie de chaque message" src="docs/captures/historique-clair.png" width="900">
  </picture>
</p>

> Les captures montrent des données fictives (mode démonstration).

## Pourquoi MailBridge ?

Beaucoup de logiciels ne savent envoyer un e-mail que par un serveur SMTP « classique » ou par Outlook, alors que
Microsoft 365 a coupé l'authentification simple. MailBridge se place entre les deux : le logiciel parle SMTP à
**127.0.0.1**, MailBridge livre le message par un canal moderne et authentifié.

```
 Sage 50 ──SMTP──▶ MailBridge (127.0.0.1:587 / 465) ──▶ étape 1 : envoi ──▶ destinataires
  identifiant = profil     │                               Microsoft 365 / Brevo / SMTP
                           └─ file d'attente + historique ──▶ étape 2 (facultative) : copie dans les Éléments envoyés Exchange
```

- **Profils d'envoi.** L'identifiant SMTP saisi dans le logiciel choisit un *profil* : moyen d'envoi, identité de
  l'expéditeur, copie Exchange éventuelle. Le mot de passe local est généré par l'application (ce n'est **pas** un mot de
  passe Microsoft 365).
- **Deux étapes indépendantes.** L'envoi et la copie ont chacun leur statut, leurs reprises et leur délai. Une copie qui
  échoue ne peut **jamais** renvoyer le message au destinataire ; l'historique propose « renvoyer » et « refaire seulement la copie ».
- **Connexion Microsoft 365 dans votre navigateur** (OAuth2 + PKCE, client public, aucun secret). Les boîtes déléguées ou
  partagées s'ajoutent par leur adresse et sont vérifiées.
- **Copie « envoyé par Exchange ».** Le message archivé apparaît dans les Éléments envoyés comme un vrai message
  envoyé, pas comme un brouillon ([détails](docs/exchange-copy.md)).
- **Brevo.** Envoi par SMTP, statuts (délivré, ouvert, rebond) relevés par l'API en tâche de fond.

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/captures/profils-sombre.png">
    <img alt="Profil d'envoi : valeurs à saisir dans le logiciel, avec boutons Copier" src="docs/captures/profils-clair.png" width="900">
  </picture>
</p>

## Installer

1. Téléchargez `MailBridge_X.Y.Z_x64-setup.exe` depuis la [dernière release](https://github.com/nestyxx/mailbridge/releases/latest).
2. Lancez-le : l'installation se fait pour votre utilisateur, sans droits administrateur.
3. Si Windows SmartScreen affiche « Windows a protégé votre ordinateur » (réputation d'un éditeur récent), cliquez sur
   *Informations complémentaires* puis *Exécuter quand même*. Le code est ici : relisez-le ou compilez-le vous-même.

Prérequis : Windows 10 ou 11 (WebView2). L'application se met ensuite à jour toute seule : une bannière propose
l'installation (mises à jour **signées**, rien ne s'installe sans votre clic).

## Premiers pas

Au premier lancement, un **assistant** suit ce que vous avez réellement fait (compte connecté, profil créé, logiciel connecté, premier message reçu) et vous indique l'étape suivante.

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/captures/demarrage-sombre.png">
    <img alt="Assistant de premier lancement : étapes avec progression" src="docs/captures/demarrage-clair.png" width="900">
  </picture>
</p>

1. **Comptes** : connectez votre compte Microsoft 365 (page web de connexion) et/ou saisissez une clé Brevo.
   Sans application Entra personnelle, voir [docs/entra-app-registration.md](docs/entra-app-registration.md).
2. **Profils d'envoi → Nouveau profil** : nom, identifiant SMTP, expéditeur, moyen d'envoi, copie Exchange (facultatif).
   Bouton **Tester la connexion** : authentification vérifiée sans rien envoyer.
3. Dans votre logiciel, choisissez l'envoi par serveur SMTP et recopiez les valeurs du panneau de droite
   (serveur `127.0.0.1`, port 587 ou 465, identifiant, mot de passe local).
   Exemple pas à pas : [docs/sage-setup.md](docs/sage-setup.md).

## Fonctions utiles

- **Modèles de profils** (Sage 50, scanner ou copieur, ERP, boîte Microsoft 365) : le formulaire est pré-rempli avec les
  réglages conseillés.
- **Taille des messages** : un message trop gros pour le fournisseur (Brevo 20 Mo, Microsoft 365 35 Mo) est refusé
  immédiatement avec un message clair, au lieu d'un échec silencieux plus tard.
- **Alertes de quota** : notification quand un profil atteint 80 % puis 100 % de sa limite d'envois par 24 h.
- **Résumé du matin** (facultatif) : une notification récapitule les dernières 24 h (envoyés, échecs, rebonds).
- **Historique** : filtres par période, par état et par distribution (distribués, lus, lien cliqué, rebonds), parcours
  d'un message en chronologie, affichage compact, raccourcis clavier (`/`, flèches, `Échap`).
- **Pause / reprise** : les messages restent en file ; l'icône de la zone de notification affiche le nombre d'échecs à vérifier.
- **Forcer l'expéditeur** (par profil) : réécrit `From:` et l'enveloppe, l'expéditeur d'origine passe en `Reply-To:`.
- **Copie cachée systématique (Cci)** par profil, par exemple vers une boîte d'archive.
- **Limite d'envois par 24 h** par profil : au-delà, les messages attendent et partent seuls.
- **Écoute sur le réseau local** (facultative) : d'autres postes envoient par ce serveur ; seules les adresses privées
  sont acceptées, jamais Internet, l'authentification reste obligatoire.
- **TLS** : STARTTLS (587) et TLS direct (465) ; une autorité locale restreinte à `localhost`/`127.0.0.1` s'installe dans
  Windows pour les logiciels qui vérifient le certificat.
- **Historique** filtrable, export CSV, actions par message (renvoyer, refaire la copie, statut Brevo, enregistrer le `.eml`),
  notifications bureau en cas d'échec.
- **Sauvegarde** de la configuration (export/import, jamais de mot de passe ni de jeton), thème clair / sombre / auto,
  menu réductible, démarrage avec Windows.
- **Diagnostic** du dialogue SMTP (EHLO, STARTTLS, AUTH, domaine de MAIL FROM, taille), jamais le contenu.

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/captures/reglages-sombre.png">
    <img alt="Réglages : ports, écoute réseau, certificat local" src="docs/captures/reglages-clair.png" width="900">
  </picture>
</p>

## Confidentialité

- **Aucune télémétrie.** Aucun compte chez moi, aucun serveur à moi.
- Les mots de passe, jetons et clés sont rangés dans le **gestionnaire d'identifiants Windows**, jamais dans un fichier de l'application.
- Aucun contenu de message ni pièce jointe dans les journaux. Les messages bruts sont purgés après un délai réglable
  (l'historique conserve les métadonnées).
- Par défaut, l'écoute est limitée à `127.0.0.1`. Voir aussi la [politique de sécurité](SECURITY.md).

## Dépannage

| Symptôme | Que faire |
|---|---|
| Sage affiche « Envoi d'e-mail impossible » | Vérifiez que MailBridge est lancé, que le serveur est `127.0.0.1`, le port 587 ou 465, et que l'identifiant et le mot de passe sont ceux du profil. Le panneau du profil indique « Un logiciel s'est connecté… » dès que Sage s'authentifie. Sinon, activez le **Diagnostic SMTP** dans les réglages : le journal montre ce que Sage a fait. |
| Erreur de certificat ou de TLS | Installez l'autorité locale (**Réglages → Certificat local**), pour l'utilisateur courant ou pour tout l'ordinateur, puis essayez l'autre port (587 ou 465). |
| La configuration de Sage est partagée entre plusieurs postes | Chaque poste a son propre MailBridge : saisissez le même mot de passe partout avec **Choisir le mot de passe** (voir [docs/sage-setup.md](docs/sage-setup.md)). |
| Message refusé tout de suite (« trop gros ») | Le fournisseur limite la taille : Brevo 20 Mo, Microsoft 365 35 Mo, pièces jointes comprises. |
| Bandeau « Statuts Brevo indisponibles » | Si la liste d'adresses IP autorisées de Brevo est activée, ajoutez l'adresse du poste ; une limite de requêtes atteinte se résout toute seule. |
| Un port est déjà utilisé | Changez les ports dans **Réglages → Serveur SMTP local** (Sage n'accepte que 587 et 465). |
| Windows SmartScreen bloque l'installeur | *Informations complémentaires* puis *Exécuter quand même* ; l'installeur est signé, mais la réputation d'un éditeur récent se construit avec le temps. |

## Limites à connaître

- Windows uniquement pour l'instant.
- Le logiciel d'envoi doit savoir utiliser un serveur SMTP avec authentification.
- Test réel validé : connexion Microsoft 365, envoi Graph depuis une boîte déléguée, envoi Brevo, copie dans les
  Éléments envoyés. Les retours sur d'autres logiciels sont les bienvenus (ouvrez un ticket).
- Si la liste « IP autorisées » de Brevo est activée, l'IP du poste doit y figurer (l'application le signale).

## Organisation du dépôt

| Chemin | Contenu |
|---|---|
| `crates/core` | Tout ce qui n'est pas l'interface : serveur SMTP, base SQLite, file d'envoi en deux étapes, fournisseurs (Graph, Brevo, SMTP), OAuth, TLS. Testé seul. |
| `src-tauri` | Coque Tauri : zone de notification, démarrage automatique, commandes vers le moteur, images de l'installeur (`nsis/`). |
| `src` | Interface React / Tailwind 4, thèmes clair et sombre. |
| `docs` | Guides, et `docs/captures` pour les captures du README (mode démo, données fictives). |
| `scripts` | Signature du code (`signer.ps1`) et images de l'installeur (`images-installeur.ps1`). |
| `branding` | Icône de l'application (`icone.svg`). |
| `.github` | Intégration continue, compilation de test de l'installeur, modèles de tickets, soutien. |

## Documentation

[Configurer son logiciel (exemple Sage 50)](docs/sage-setup.md) · [Application Entra](docs/entra-app-registration.md) ·
[Copie Exchange](docs/exchange-copy.md) · [Publier une version](docs/releasing.md) · [Sécurité](SECURITY.md)

## Soutenir mes projets

MailBridge est **gratuit et le restera** : pas de publicité, pas de compte, pas de version payante. Il fait partie des petits
outils libres que je développe sur mon temps libre. Si l'application vous est utile et que vous avez envie de m'encourager,
vous pouvez [m'offrir un café sur Ko-fi](https://ko-fi.com/nestyx) : c'est libre, sans contrepartie, et cela m'aide à
consacrer du temps aux corrections et aux nouveautés. Un ticket, une idée ou une étoile sur le dépôt aident tout autant. Merci !

## Contribuer

Idées, retours et contributions sont les bienvenus : ouvrez un ticket pour discuter d'une évolution. Pour développer et
tester, voir [CONTRIBUTING.md](CONTRIBUTING.md).

## Licence et remerciements

[MIT](LICENSE). MailBridge s'appuie sur [Tauri](https://tauri.app), [React](https://react.dev), [Vite](https://vite.dev),
[Tailwind CSS](https://tailwindcss.com), [lettre](https://lettre.rs) et [rustls](https://github.com/rustls/rustls).
Polices : voir [THIRD-PARTY-NOTICES.md](THIRD-PARTY-NOTICES.md).
