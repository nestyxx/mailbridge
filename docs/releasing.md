# Publier une version et mises à jour automatiques

MailBridge se met à jour comme les autres applications Arobase : 20 secondes après le lancement, puis toutes les 4 heures, il demande
`latest.json` à GitHub. Un paquet plus récent et **signé** est proposé dans un bandeau (« Version X disponible ») et s'installe en un
clic ; l'application redémarre toute seule. Le paquet est vérifié avec la clé publique de `src-tauri/tauri.conf.json` : tout ce qui
n'est pas signé avec notre clé est refusé.

## Les éléments

| Élément | Où |
|---|---|
| Clé de signature des mises à jour (privée) | hors du dépôt (`_secrets/mailbridge-updater.key`). **Ne jamais la valider dans git, ne jamais la perdre** : sans elle, les applications installées ne peuvent plus se mettre à jour. |
| Clé publique et adresse des mises à jour | `src-tauri/tauri.conf.json` → `plugins.updater` |
| Signature du code Windows (SmartScreen) | `scripts/signer.ps1`, appelé par `bundle.windows.signCommand` : Azure Artifact Signing via signtool. La configuration est hors du dépôt (`_secrets/azure-signing.json` / `.env`) ; sans elle, les fichiers restent non signés et la compilation continue. |
| Compilation et publication officielles | `_deploy/publier_mailbridge.py` (hors de ce dépôt) |
| Compilations de test sur GitHub | Flux « Compiler l'installeur » (onglet Actions) : installeurs non signés, pour vérifier que la compilation passe sur un poste propre |

## Publier une version

1. Augmenter la version dans `package.json`, `Cargo.toml` et `src-tauri/tauri.conf.json` (le même numéro) et dans `CHANGELOG.md`
   (déplacer la section « Non publié » sous le nouveau numéro, avec la date AAAA-MM-JJ).
2. Valider (commit) et pousser.
3. `python _deploy/publier_mailbridge.py "Notes de version"` : compile (exécutables et installeur signés avec le certificat de
   signature de code, paquet de mise à jour signé avec la clé de mise à jour), puis crée la release GitHub `vX.Y.Z` avec l'installeur
   et `latest.json` en pièces jointes. Le **SHA-256** de l'installeur est ajouté aux notes de la release.
4. Les applications installées proposent la mise à jour dans les 4 heures (ou aussitôt avec *Réglages → Rechercher une mise à jour*).

## Adresse des mises à jour

`tauri.conf.json` ne contient qu'une seule adresse, indépendante de tout autre serveur :
`https://github.com/nestyxx/mailbridge/releases/latest/download/latest.json` (le `latest.json` de la release la plus récente ; son
champ `url` pointe vers l'installeur de la même release).

Si elle ne répond pas, l'application reste simplement sur sa version (la page des réglages indique alors que le serveur de mises à
jour est injoignable).
