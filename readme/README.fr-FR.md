<div align="center">

<img src="logo.png" alt="Logo de e" width="128">

# e

</div>

<div align="center">

[English](../README.md) | [简体中文](README.zh-CN.md) | [日本語](README.ja-JP.md) | Français

</div>

`e` est une interface de terminal pour Pi, Codex, Antigravity et [DeepSeek Harness (DSH)](https://github.com/deepseek-ai/deepseek-harness). Elle lance chaque agent via sa propre interface en ligne de commande.

> Le projet est encore à un stade précoce. Windows et PowerShell constituent l’environnement principalement pris en charge ; des binaires précompilés sont aussi disponibles pour Linux x64.

https://github.com/user-attachments/assets/45a75c55-7e3b-4af3-b1e2-1c6306b80358

## Démarrage rapide

### Installation

Installez `e` et `e-server` ensemble depuis [crates.io](https://crates.io/crates/e-agent) :

```bash
cargo install e-agent --locked
```

Pour utiliser les binaires précompilés, téléchargez l’archive ZIP pour Windows x64 ou tarball pour Linux x64 depuis [GitHub Releases](https://github.com/gloridifice/e-agent-tui/releases). Vérifiez-la avec `SHA256SUMS`, puis extrayez les deux exécutables dans le même répertoire du `PATH`.

Installez l’environnement d’exécution de l’agent choisi, puis connectez-vous depuis sa ligne de commande :

- **Pi (par défaut) :** exécutez `npm install --global @earendil-works/pi-coding-agent`, puis lancez `e` dans le répertoire de votre projet.
- **Codex ou Antigravity :** ajoutez `codex` ou `agy` au `PATH`, puis lancez `e --agent codex` ou `e --agent antigravity`.
- **DSH :** installez [Git](https://git-scm.com/) et exécutez `npm install --global pnpm @deepseek-ai/dsh`. Lancez `e dsh setup` avant `e --agent dsh`. Le bridge actuel ne permet qu’une seule tentative d’envoi par session. Voir le [guide DSH](../doco/guides/dsh-integration.md).

Consultez `e --help` pour les options de lancement et `/help` dans l’application pour les raccourcis clavier.

### Mise à jour

Fermez `e` et arrêtez toute instance de `e-server` avant la mise à jour. Relancez `cargo install e-agent --locked` ou remplacez les deux exécutables par ceux de la même version. Si Cargo indique que `e-server` est installé séparément, désinstallez d’abord ce paquet. Si vous utilisez DSH, relancez `e dsh setup` et redémarrez DSH après la mise à jour de `e` ou de DSH.

## Fonctionnalités

- Affichage progressif du Markdown avec coloration syntaxique, tableaux, diagrammes Mermaid et aperçu des diffs.
- Panneau Preview redimensionnable et mode Reading pour consulter les messages et les sorties des outils.
- Édition multiligne, historique de saisie, complétion des commandes et des chemins, et mise en file des prompts.
- Choix de l’agent, du modèle et de l’effort de raisonnement, avec des macros de prompts réutilisables pour Pi.
- Conversations sauvegardées et volets côte à côte pour créer une branche ou une copie de l’historique.
- Délégation en arrière-plan depuis Pi et Codex, avec historique et résultats des tâches.
- Commandes shell locales non interactives, exécutées avec vos permissions et exclues du contexte du modèle et de l’historique de l’agent.
- Thèmes personnalisés, raccourcis configurables et interface en anglais ou en chinois simplifié.

## Configuration

Utilisez `/settings` pour les préférences courantes ou `/econfig` pour localiser le répertoire de configuration :

- Windows : `%APPDATA%\e`
- Linux : `$XDG_CONFIG_HOME/e` (par défaut `~/.config/e`)
- macOS : `~/.config/e`

Les paramètres sont stockés dans `config.toml` ; définissez `language = "zh-CN"` pour activer le chinois simplifié. L’anglais est la langue par défaut et de repli. Chaque agent gère ses propres identifiants et fichiers de session natifs.

Personnalisez `key_mapping.toml` à l’aide du [guide des raccourcis](../doco/guides/key-mapping.md) et des [raccourcis par défaut](../crates/e-tui/assets/default_key_mapping.toml). Ajoutez vos fichiers TOML de thèmes dans `themes/`, en prenant les [thèmes fournis](../crates/e-tui/assets/themes/) comme exemples. `/reload` recharge les réglages locaux et les thèmes.

## Compiler depuis les sources

Git et Rust/Cargo sont nécessaires. Les prérequis d’exécution indiqués plus haut restent applicables.

```bash
git clone https://github.com/gloridifice/e-agent-tui.git e
cd e
cargo build --release --locked -p e-agent --bins
```

Les deux exécutables se trouvent dans `target/release/` (avec l’extension `.exe` sous Windows). Pour l’installation depuis une copie du dépôt, les modifications du bridge et les builds de profilage, consultez le [guide de développement](../doco/guides/development.md).

## Licence

Sous licence [MIT](../LICENSE-MIT) ou [Apache-2.0](../LICENSE-APACHE), au choix.

## Développement

Les issues sont les bienvenues. Les pull requests ne sont pas encore acceptées tant que le projet reste un prototype.

- [Index de la documentation](../doco/README.md)
- [Guide de développement](../doco/guides/development.md)
- [Architecture](../doco/architecture.md)
- [Tests et validation](../doco/guides/testing.md)
- [Dépannage](../doco/guides/troubleshooting.md)
