# Politique de sécurité

## Conception

* Le serveur SMTP écoute sur `127.0.0.1` par défaut. Un réglage facultatif l'ouvre aussi au réseau local : seules les adresses
  privées (RFC 1918, lien local) sont acceptées, jamais celles d'Internet, avec une autorité de certification réseau distincte,
  limitée par contraintes de nom au nom de l'ordinateur et aux plages privées. L'authentification est toujours obligatoire ;
  l'identifiant choisit le profil d'envoi. L'authentification en clair n'est proposée que sous TLS ou depuis la boucle locale.
* Les secrets (mots de passe SMTP locaux, clés SMTP, clés d'API, jetons de renouvellement OAuth) sont rangés dans le
  Gestionnaire d'identifiants de Windows. La base ne contient que des références. Aucun secret n'est écrit dans les journaux,
  les diagnostics ou l'historique.
* Les journaux et les diagnostics ne contiennent jamais le contenu des messages, les pièces jointes, les mots de passe ni les
  adresses complètes.
* L'autorité de certification locale est restreinte par **contraintes de nom** à `localhost`, `127.0.0.1` et `::1`. Sa clé
  privée est un fichier du dossier de données de l'application (`tls\ca.key.pem`) : protégez ce dossier comme le reste de votre
  profil utilisateur.
* La connexion à Microsoft 365 utilise le flux « code d'autorisation » avec PKCE et une redirection sur la boucle locale ; le
  paramètre `state` est vérifié.
* Aucune télémétrie, aucun accès réseau autre que vers les fournisseurs que vous configurez.

## Signaler une faille

N'ouvrez pas de ticket public. Utilisez le signalement privé de GitHub (onglet « Security » du dépôt), avec une description et
les étapes pour reproduire. N'y joignez aucune donnée réelle de client.
