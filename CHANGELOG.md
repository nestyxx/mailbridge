# Journal des modifications

Format inspiré de [Keep a Changelog](https://keepachangelog.com/fr/), numérotation [SemVer](https://semver.org/lang/fr/), dates au format AAAA-MM-JJ.

## [0.4.3] - 2026-12-16

### Corrigé
- Les accents de l'objet des e-mails de Sage s'affichaient « Derni�re relance » chez le destinataire : Sage écrit l'objet en Windows-1252 brut, sans le codage RFC 2047 que doit avoir un en-tête avec accents, et Exchange ou Brevo le prenaient pour de l'UTF-8 invalide. MailBridge recode désormais ces en-têtes (objet, noms affichés…) en UTF-8 codé avant l'envoi ; le corps et les autres en-têtes restent intacts, et l'historique affiche le bon objet.

### Modifié
- Documentation, commentaires du code, messages affichés par le moteur et flux d'intégration continue passés en français.
- README complété : utilisation, dépannage, limites connues et organisation du dépôt.
- Les messages du serveur SMTP vus par le logiciel d'envoi (Sage 50…) sont en français.
- Les notes de release indiquent le SHA-256 de l'installeur.
- Dependabot : mises à jour de version désactivées (les versions de Tauri restent alignées à la main), alertes de sécurité conservées ; l'alerte sur `glib` (partie Linux de Tauri, inutilisée sous Windows) est fermée.

## [0.4.2] - 2026-12-01

### Ajouté
- « Choisir le mot de passe » : le mot de passe SMTP local d'un profil peut être saisi à la main (8 caractères minimum), pour que plusieurs ordinateurs partageant la même configuration Sage utilisent le même identifiant et le même mot de passe. Documenté dans `docs/sage-setup.md`.

## [0.4.1] - 2026-11-30

### Corrigé
- Statuts Brevo : le rafraîchissement en arrière-plan interrogeait Brevo trop souvent (toutes les 2 minutes pour chaque message, y compris ceux déjà lus) et pouvait atteindre sa limite de requêtes, d'où un bandeau rouge. L'intervalle s'allonge désormais avec l'âge du message (2 min, 5 min, 30 min, 3 h), les messages lus ne sont vérifiés qu'une fois toutes les 30 minutes pendant un jour, et une limite atteinte met le rafraîchissement en pause 15 minutes sans alarme.

## [0.4.0] - 2026-11-30

### Ajouté
- Assistant de premier lancement (compte, profil, logiciel connecté, premier message) avec progression en direct, et état vide illustré.
- Modèles de profils : Sage 50, scanner ou copieur, ERP, boîte Microsoft 365, profil vide.
- Limite de taille des messages selon le fournisseur (Brevo 20 Mo, Microsoft 365 35 Mo) : le logiciel reçoit tout de suite un `552` explicite au lieu d'un échec silencieux tardif.
- Alertes de quota à 80 % et 100 % de la limite de 24 h d'un profil (notification Windows, une fois par niveau).
- Notification facultative du résumé des dernières 24 h, le matin.
- Historique : filtres par période et par distribution, « Effacer les filtres », chronologie d'un message (« Parcours »), affichage compact, raccourcis clavier (`/`, flèches ou `j`/`k`, `Échap`).
- Message de test : le résultat (envoyé, archivé, distribué, lu) s'affiche en direct dans le panneau du profil ; l'adresse de test est mémorisée.
- L'icône de la zone de notification affiche le nombre d'échecs à vérifier.
- Réglages : options du résumé, raccourcis clavier, « Soutenir le projet » (Ko-fi, GitHub).
- Mode démo `?demo=vide` et `?demo=profil` pour revoir les écrans de premier lancement.

## [0.3.3] - 2026-11-30

### Ajouté
- Historique : colonne « Distribution » (événements Brevo : Distribué, Lu, Lu, lien cliqué, Rebond…) avec un point coloré, aussi dans le détail d'un message.
- Infobulles stylées (thème sombre compris) à la place des infobulles natives de Windows.
- Modèles de tickets, analyse des secrets et signalement privé des failles sur le dépôt.

### Modifié
- L'ouverture de la page Profils sélectionne le premier profil.
- Les statuts Brevo continuent d'être rafraîchis après une ouverture (toutes les 2 minutes, pendant 3 jours), pour enregistrer un clic ultérieur.
- Les entrées du menu n'affichent plus d'infobulle quand le menu est déployé.

## [0.3.2] - 2026-11-30

### Modifié
- Installeur Windows aux couleurs d'Arobase (bandeau et panneau latéral avec le logo, icône de l'installeur), comme les autres applications.
- L'installeur arrête MailBridge s'il tourne avant une mise à jour ou une désinstallation, puis rafraîchit les icônes.

## [0.3.1] - 2026-11-30

### Corrigé
- Sage 50 échouait avec « Envoi d'e-mail impossible » (`250-AUTH PLAIN LOGIN`, `250-SIZE …` affichés comme erreur) : les clients qui lisent une réponse par lecture ne recevaient qu'une partie de la réponse multiligne à EHLO. Chaque réponse, multiligne comprise, part désormais en une seule écriture.

## [0.3.0] - 2026-11-30

### Ajouté
- Bouton « Tester la connexion » dans l'éditeur de profil (s'authentifie auprès du fournisseur et vérifie la boîte d'archivage, n'envoie rien).
- Écoute facultative sur le réseau local (adresses privées uniquement), avec une autorité de certification réseau liée au nom et aux adresses de l'ordinateur, exportable.
- Limite de messages par 24 h pour chaque profil (les messages en trop attendent et partent seuls).
- Copie cachée systématique (Cci) pour chaque profil.
- Signature du code des exécutables et de l'installeur (Azure Artifact Signing).

### Modifié
- Les mises à jour automatiques viennent uniquement des releases GitHub du dépôt.
- Le dépôt est public ; licence MIT ; README avec captures.

### Corrigé
- Avertissement React (clé manquante) dans le panneau de configuration du profil.

## [0.2.0] - 2026-11-30

Première version publiée : serveur SMTP local (587 STARTTLS, 465 TLS), profils d'envoi, envoi par Microsoft 365 (Graph), Brevo ou SMTP, copie dans les Éléments envoyés d'Exchange en étape distincte, historique avec renvoi et refaire la copie, pause, forcer l'expéditeur, export de la configuration, diagnostic SMTP, thèmes clair et sombre.
