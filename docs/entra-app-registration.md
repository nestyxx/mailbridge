# Créer l'inscription d'application Entra (connexion Microsoft 365)

MailBridge se connecte à Microsoft 365 comme n'importe quelle application de bureau : il ouvre votre navigateur, vous vous
connectez, et il reçoit un jeton sur une adresse de la boucle locale. Pour cela, il lui faut un **identifiant d'application
(client)** issu d'une inscription d'application dans Microsoft Entra ID. C'est un *client public* : **aucun secret client** n'est
créé ni utilisé.

L'inscription est la vôtre (une par organisation) ; aucun identifiant client n'est fourni avec le projet.

## Étapes (centre d'administration Microsoft Entra)

1. **Identité → Applications → Inscriptions d'applications → Nouvelle inscription.**
   * Nom : `MailBridge`.
   * Types de comptes pris en charge : *Comptes dans un annuaire organisationnel* (multilocataire), pour que la même inscription
     serve à toute organisation Microsoft 365 qui utilise l'application. Un seul locataire convient aussi pour un usage purement interne.
   * URI de redirection : plateforme **Applications mobiles et de bureau** (client public), valeur `http://localhost`.
     Entra ignore le port pour les redirections sur la boucle locale : le port aléatoire choisi par MailBridge est donc accepté.
2. **Authentification → Paramètres avancés → Autoriser les flux de clients publics : Oui.**
3. **Autorisations d'API → Ajouter une autorisation → Microsoft Graph → Autorisations déléguées**, ajouter :
   `offline_access`, `User.Read`, `Mail.Send`, `Mail.Send.Shared`, `Mail.ReadWrite`, `Mail.ReadWrite.Shared`.
   Si votre locataire limite le consentement des utilisateurs, un administrateur doit **accorder le consentement administrateur**.
4. Copier l'**ID d'application (client)** (et l'**ID de l'annuaire (locataire)** si vous le préférez à `organizations`).
5. Dans MailBridge : **Réglages → Microsoft 365**, les coller, **Enregistrer**, puis **Comptes → Se connecter à Microsoft 365**.

## Consentement

* **Consentement administrateur.** Entra refuse le consentement des utilisateurs pour les nouvelles applications multilocataires
  dont l'éditeur n'est pas *vérifié* (« Approbation de l'administrateur requise »). Dans votre propre locataire, cliquez une fois
  sur *Autorisations d'API → Accorder le consentement administrateur*. Pour une autre organisation, un administrateur ouvre l'adresse
  de consentement `https://login.microsoftonline.com/<locataire>/adminconsent?client_id=<id client>` et approuve.
* Pour que les utilisateurs puissent consentir eux-mêmes, vérifiez l'éditeur (identifiant Microsoft Partner Network) dans
  *Personnalisation et propriétés*.

## Boîtes déléguées et partagées

Connectez-vous avec l'utilisateur qui a les droits, puis **Comptes → Boîtes déléguées ou partagées → ajouter l'adresse de la boîte**.
MailBridge la vérifie en lisant son dossier *Éléments envoyés*. Erreurs fréquentes :

| Message | Signification / solution |
|---|---|
| Accès refusé (`ErrorAccessDenied`) | L'utilisateur n'a pas le **Contrôle total** (nécessaire pour lire le dossier et archiver une copie). |
| Autorisation « Envoyer en tant que » ou « Envoyer de la part de » manquante | Accorder **Envoyer en tant que** ou **Envoyer de la part de** sur la boîte à l'utilisateur (centre d'administration Exchange ou `Add-RecipientPermission`). |
| Boîte ou élément introuvable | Mauvaise adresse, ou la boîte n'est pas une boîte Exchange Online. |
| Connexion expirée ou révoquée | Reconnecter le compte (jeton révoqué, mot de passe changé, accès conditionnel…). |

Éléments envoyés des **boîtes partagées** : par défaut, Exchange range les messages envoyés *en tant que* boîte partagée dans les
Éléments envoyés de **l'expéditeur**, pas dans ceux de la boîte partagée. Pour changer cela, un administrateur règle, pour chaque boîte :

```powershell
Set-Mailbox partagee@votre-domaine.example -MessageCopyForSentAsEnabled $true -MessageCopyForSendOnBehalfEnabled $true
```

(Consultez la documentation Microsoft à jour et **testez avec un vrai message** : le comportement dépend du locataire et du mode
d'envoi.)

## Moindre privilège

Les autorisations déléguées n'accordent que ce que l'utilisateur connecté peut déjà faire. Pour empêcher l'application d'atteindre
d'autres boîtes que prévu, appuyez-vous sur les droits Exchange : ne donnez à l'utilisateur de droits que sur les boîtes que
MailBridge doit utiliser.
