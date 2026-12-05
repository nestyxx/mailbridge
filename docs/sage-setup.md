# Configurer Sage 50

Sage 50 (présentation testée : version 6.7 et 6.8) propose deux façons d'envoyer des e-mails depuis **Préférences → « Paramètres
d'envoi d'e-mail »** : *le client de messagerie par défaut* (MAPI / Outlook) ou *un compte de messagerie web*. MailBridge utilise la seconde.

## 1. Dans MailBridge

1. **Profils d'envoi → Nouveau profil.** Choisissez un modèle (Sage 50 convient), un nom, un *identifiant SMTP* (n'importe quelle
   chaîne, par exemple `contact@votre-domaine.example`), l'adresse expéditrice et le moyen d'envoi (Brevo, Microsoft 365 ou SMTP).
2. Enregistrez. Le panneau de droite « Configurer le logiciel d'envoi » affiche les valeurs à saisir dans Sage, chacune avec un
   bouton Copier, ainsi que le **mot de passe local** généré.

## 2. Dans Sage (« Utiliser une messagerie web »)

| Champ de Sage | Valeur |
|---|---|
| E-mail | l'adresse expéditrice du profil (affichée dans le panneau) |
| Mot de passe | le **mot de passe local** généré par MailBridge (pas votre mot de passe Microsoft 365 ou Brevo) |
| Identifiant | l'identifiant SMTP du profil |
| Serveur sortant | `127.0.0.1` |
| Port | `587` ou `465` (la liste déroulante ne propose que ces deux) |

La liste des ports de Sage 50 est fermée (465 et 587), c'est pourquoi MailBridge écoute sur les deux : **587 = STARTTLS**,
**465 = TLS implicite**. Le port 25 peut être activé dans les réglages pour les logiciels qui en ont besoin.

> Gardez vos propres captures de ces fenêtres hors du dépôt : elles montrent en général de vrais domaines et de vrais identifiants.

## 3. Quel port ?

Commencez par **587**. Si Sage refuse la connexion ou signale une erreur TLS :

1. Activez le **Diagnostic SMTP** dans les réglages et faites un essai : le journal montre ce qu'a fait Sage (EHLO, STARTTLS ou non,
   AUTH ou non, MAIL FROM, taille). Il ne contient jamais le contenu des messages ni les mots de passe.
2. Si Sage vérifie le certificat, installez l'autorité locale (**Réglages → Certificat local**) : *utilisateur courant* si Sage
   s'exécute sous votre compte, *tout l'ordinateur* (invite UAC) s'il s'exécute sous un autre compte ou comme service. Réessayez ensuite
   en 587, ou en 465 si Sage suppose le TLS implicite sur ce port.
3. Si le journal affiche `MAIL avant AUTH`, Sage ne s'authentifie pas : vérifiez que les champs *Identifiant* et *Mot de passe* sont remplis.

## 4. Vérifier la connexion

Le panneau du profil affiche **« Un logiciel s'est connecté avec ce profil il y a … »** dès que Sage s'authentifie avec l'identifiant du
profil. S'il indique « Aucun logiciel ne s'est encore connecté » après un essai d'envoi, Sage n'a jamais atteint MailBridge (mauvais
serveur ou port, application arrêtée, pare-feu).

## 5. Tester

Utilisez **Tester** dans le profil (envoie un message de test par le même chemin), puis envoyez un vrai document depuis Sage et
regardez l'onglet **Historique** : *Envoi* est le statut de la distribution, *Copie* celui de l'archivage Exchange.

## Remarques

* Un identifiant SMTP = un profil. Pour envoyer certains documents sous une autre identité, créez un autre profil et un autre
  identifiant, et changez en conséquence les paramètres de messagerie de Sage.
* L'application doit être lancée (elle vit dans la zone de notification et peut démarrer avec Windows).
* Rien en dehors de `127.0.0.1` ne peut se connecter au serveur local (sauf si vous activez l'écoute sur le réseau local).
* Un message trop gros pour le fournisseur (Brevo 20 Mo, Microsoft 365 35 Mo) est refusé tout de suite avec un message clair
  que Sage affiche.

## Plusieurs ordinateurs partageant la même configuration Sage

Quand les paramètres de messagerie de Sage sont enregistrés dans les données communes de l'entreprise (mêmes identifiant et mot de
passe pour tous les utilisateurs), chaque ordinateur fait tourner **son propre** MailBridge, et chacun génère son propre mot de passe
local. Ils doivent tous être identiques :

1. Sur le premier ordinateur, créez le profil, puis **Choisir le mot de passe** et saisissez un mot de passe de votre choix
   (8 caractères minimum, pas un mot de passe Microsoft 365 ou Brevo).
2. Sur chacun des autres ordinateurs, créez un profil avec **le même identifiant SMTP** (utilisez *Réglages → Exporter la
   configuration* puis *Importer…* pour copier les profils ; les clés et jetons ne sont pas exportés et sont à ressaisir), puis
   **Choisir le mot de passe** avec la même valeur.
3. Dans Sage, saisissez cet identifiant et ce mot de passe une seule fois : cela fonctionne depuis tous les ordinateurs.

L'adresse expéditrice, le moyen d'envoi et la copie Exchange peuvent différer d'un ordinateur à l'autre ; seuls l'identifiant et le mot
de passe local doivent correspondre à ce que Sage envoie.
