# Contribuer à MailBridge

Merci de l'intérêt porté au projet. Pour une évolution importante, ouvrez d'abord un ticket afin d'en discuter.

## Développement

Prérequis : Rust stable, Node 20+, [prérequis Tauri pour Windows](https://tauri.app/start/prerequisites/) (outils C++ de
Visual Studio, WebView2).

```powershell
npm install
npm run dev                    # application complète (Tauri)
npm run web                    # interface seule dans un navigateur ; ajouter /?demo pour des données fictives
npm test                       # tests du front
npx tsc --noEmit               # typage
cargo test --workspace         # tests du cœur (serveur SMTP, file, fournisseurs, OAuth, TLS)
cargo clippy -p mailbridge-core --all-targets -- -D warnings
```

Pour lancer une instance isolée qui ne touche ni vos données ni votre gestionnaire d'identifiants, définissez
`MAILBRIDGE_DATA_DIR` sur un dossier vide avant de démarrer.

## Structure

| Chemin | Contenu |
|---|---|
| `crates/core` | Tout ce qui n'est pas l'interface : serveur SMTP, base, file à deux étapes, fournisseurs, OAuth, TLS. Testable seul. |
| `src-tauri` | Coque Tauri : zone de notification, démarrage automatique, commandes vers le moteur. |
| `src` | Interface React / Tailwind 4. |
| `docs` | Guides ; `docs/captures` contient les captures du README (mode démo, données fictives). |

## Règles

- Jamais de contenu de message, de pièce jointe, de mot de passe ou de jeton dans les journaux ou les diagnostics.
- Une copie Exchange qui échoue ne doit jamais provoquer un nouvel envoi.
- Aucun identifiant, domaine ou capture réels dans le dépôt : utilisez `example.test` et le mode démo.
- Tests verts et clippy sans avertissement avant toute proposition.

## Publier une version

Voir [docs/releasing.md](docs/releasing.md).
