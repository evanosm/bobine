# bobine-mcp

**Rôle** : passerelle stdio pour les clients MCP qui lancent un programme (Claude Desktop). Chaque ligne JSON-RPC lue sur l'entrée standard est envoyée au serveur MCP local de Bobine (`http://127.0.0.1:<port>/mcp`, avec le jeton), la réponse est écrite sur la sortie standard.

**Entrées** : messages JSON-RPC sur stdin ; `mcp.json` (adresse et jeton, écrit par Bobine quand le serveur MCP est activé) dans le dossier de données de l'app.
**Sorties** : réponses JSON-RPC sur stdout, erreurs lisibles sur stderr.

**Ne doit pas** : contenir de logique MCP (tout est dans `editor_ai::mcp`, côté app), ni parler à autre chose que `127.0.0.1`.

## Utiliser

1. Dans Bobine : Réglages IA > Serveur MCP > Activer.
2. `cargo build -p bobine-mcp --release` (au POC ; distribué avec l'app au M7).
3. Claude Desktop, `claude_desktop_config.json` :

```json
{ "mcpServers": { "bobine": { "command": "C:/chemin/vers/bobine-mcp.exe" } } }
```

Claude Code peut aussi parler directement au serveur HTTP (adresse et jeton affichés dans les réglages) :

```sh
claude mcp add --transport http bobine http://127.0.0.1:47615/mcp --header "Authorization: Bearer <jeton>"
```

Variable `BOBINE_MCP_CONFIG` : chemin d'un autre `mcp.json` (tests).
