<div align="center">

<img src="scripts/icons/bobine-logo-gradient.svg" width="96" alt="Logo de Bobine">

# Bobine

**Un éditeur vidéo léger qui tourne sur ton ordinateur, avec un agent IA au premier plan.**

Tauri 2 · Rust · wgpu · FFmpeg LGPL · React

![Licence](https://img.shields.io/badge/licence-AGPL--3.0--or--later-FF2E48?style=flat-square)
![Rust](https://img.shields.io/badge/Rust-wgpu%20%C2%B7%20FFmpeg%20%C2%B7%20cpal%20%C2%B7%20whisper-1f1f1f?style=flat-square&logo=rust)
![UI](https://img.shields.io/badge/UI-React%20%C2%B7%20TS%20strict%20%C2%B7%20Tailwind%204-1f1f1f?style=flat-square&logo=react)
![OS](https://img.shields.io/badge/macOS%20%C2%B7%20Windows%20%C2%B7%20Linux-1f1f1f?style=flat-square)

[Télécharger](https://genez.app/bobine) · [Versions publiées](https://github.com/evanosm/bobine/releases) · [SDK des plugins](https://github.com/evanosm/bobine-plugin-sdk)

</div>

<br>

## Ce qu'est Bobine

Un éditeur vidéo pour monter vite : importer ses rushes, couper, sous-titrer, exporter, presque en tâche de fond.
Tout ce qui touche l'image et le son tourne en local : décodage, compositing GPU, mixage, transcription, export.

Gratuit pour monter, sans compte, sans filigrane sur les exports. Installeur de 47 Mo sous macOS, 83 Mo sous Windows.
Couper les silences se fait en local, sans crédit. Seul Bob, l'agent IA hébergé, se paie en crédits.

Une seule **Command API** en Rust, avec annulation, pilotée de la même façon par l'interface, par Bob (l'agent
intégré) et par n'importe quel client MCP.

## In English

Bobine is a lightweight video editor for macOS and Windows (Linux in testing), free and open source (AGPL-3.0). Editing,
export, transcription and silence removal run on your computer: no account, no watermark, your footage stays local.
Bob, the built-in AI agent, proposes edits you apply or undo; the hosted agent is paid in credits, and any MCP client
(Claude Desktop, Claude Code) can drive Bobine for free. The interface is available in English and French.
[Download](https://genez.app/bobine) · [Releases](https://github.com/evanosm/bobine/releases) · build from source below.

```
            ┌──────────── UI React ────────────┐   ┌── agent IA ──┐   ┌── client MCP ──┐
            │ timeline · viewer · inspector    │   │  propositions │   │ Claude Desktop │
            └────────────────┬─────────────────┘   └──────┬───────┘   └───────┬────────┘
                             └───────────── Transaction ──┴───────────────────┘
                                                 │
                                   ┌─────────────▼─────────────┐
                                   │  editor_core : dispatch,  │
                                   │  modèle, Flicks, undo     │
                                   └─────────────┬─────────────┘
                 ┌────────────────┬──────────────┼──────────────┬────────────────┐
              media            render          audio          graphics           ai
         FFmpeg, proxys    wgpu, effets     cpal, mixage   texte, formes    whisper, VAD
```

## Télécharger

Les installeurs pour macOS, Windows et Linux (en test), avec les mises à jour automatiques, sont sur
[genez.app/bobine](https://genez.app/bobine). En accès anticipé, ils ne sont pas encore signés : macOS et Windows
demandent une confirmation à la première ouverture. Toutes les versions publiées :
[releases de ce dépôt](https://github.com/evanosm/bobine/releases).

## Compiler depuis les sources

Il faut [just](https://github.com/casey/just). `just setup` installe le reste : Rust (version figée par
`rust-toolchain.toml`), Node et pnpm, LLVM pour bindgen, FFmpeg LGPL dans `.deps/`, et sous Windows les Build Tools C++.

```sh
just setup   # une fois (sans just : bash scripts/setup-unix.sh, ou scripts/setup-windows.ps1 sous Windows)
just media   # médias de test synthétiques (bench/media, hors git)
just dev     # lance l'app
```

| Commande | Rôle |
| :-- | :-- |
| `just dev` | App en développement, front rechargé à chaud |
| `just test` | Tests Rust (workspace) et TypeScript |
| `just lint` | `cargo fmt --check`, `clippy -D warnings`, Biome, typecheck (identique à la CI) |
| `just schema` | Régénère `ui/src/bindings.ts` et `schema/commands.json` depuis Rust |
| `just bench` | Mesure les budgets (lancement, RAM, images perdues) en release |
| `just build` | Installeur local (NSIS, dmg, AppImage), FFmpeg LGPL inclus |

Deux différences avec l'app téléchargée :

- **Police** : l'interface officielle utilise Satoshi, dont la licence interdit la diffusion dans un dépôt public. Un
  build depuis les sources retombe sur la police du système (pile `--font-sans` de `ui/src/styles/tokens.css`).
- **Compte et Bob** : la connexion et Bob hébergé passent par les services en ligne de Bobine, qui ne font pas partie
  de ce dépôt. Sans eux (variables lues à la compilation, voir `.env.app.example`), l'app compilée n'a ni compte ni
  Bob ; tout le reste fonctionne, MCP compris.

## Piloter Bobine depuis Claude (MCP)

Le serveur MCP est réservé aux comptes autorisés (accès accordé par Genez) : Réglages de l'IA > Serveur MCP > Activer. Il n'écoute que sur
`127.0.0.1`, avec un jeton, et chaque modification passe par la même Command API que l'interface (donc s'annule).
La fenêtre des réglages donne la configuration à copier :

- **Claude Desktop** : la passerelle `bobine-mcp` (livrée avec l'app) dans `claude_desktop_config.json` ;
- **Claude Code** : `claude mcp add --transport http bobine http://127.0.0.1:<port>/mcp --header "Authorization: Bearer <jeton>"`.

Détails : [`crates/mcp-bridge`](crates/mcp-bridge).

## Plugins et SDK

Thèmes, plugins et skills s'installent depuis la marketplace de l'app. Un plugin tourne isolé et ne parle à Bobine
que par le protocole public de [`bobine-plugin-sdk`](https://github.com/evanosm/bobine-plugin-sdk) (MIT). Exemples
dans [`extensions/`](extensions).

## Dans le dépôt

| Dossier | Contenu |
| :-- | :-- |
| [`crates/core`](crates/core) | Modèle, temps en Flicks, Command API, undo. Ni FFmpeg ni GPU |
| [`crates/media`](crates/media) | FFmpeg : probe, décodage, proxys (`unsafe` seulement dans `ffi.rs`) |
| [`crates/render`](crates/render) | Compositing wgpu partagé par le viewer et l'export |
| [`crates/audio`](crates/audio) | Sortie cpal, horloge maître, mixage |
| [`crates/graphics`](crates/graphics) | Texte et formes sur le CPU (Parley, Vello CPU), polices OFL |
| [`crates/ai`](crates/ai) | Whisper, VAD, silences, agent LLM, serveur MCP |
| [`crates/account`](crates/account) · [`telemetry`](crates/telemetry) | Offres, droits signés vérifiés hors ligne, mesure avec consentement |
| [`crates/extensions`](crates/extensions) | Installation et exécution isolée des plugins |
| [`crates/mcp-bridge`](crates/mcp-bridge) | Binaire `bobine-mcp`, passerelle stdio vers le serveur MCP local |
| [`crates/app`](crates/app) | Tauri : IPC, lecteur, tâches de fond, bench |
| [`ui/`](ui) | React, TS strict, Tailwind 4, i18next, tokens de la DA |

Chaque crate a son `README.md` : rôle, entrées et sorties, ce qu'elle ne doit pas faire.

## Licence

Bobine est un logiciel libre sous licence [GNU AGPL-3.0-or-later](LICENSE). Vous pouvez l'utiliser (y compris pour
un travail payé), l'étudier, le modifier et le redistribuer ; une version modifiée que vous distribuez ou servez par
le réseau doit publier son code sous la même licence. Les vidéos que vous produisez avec Bobine vous appartiennent.

**Exception des plugins** : un plugin qui ne communique avec Bobine que par le protocole public du SDK n'est pas une
œuvre dérivée et peut avoir la licence de son choix, propriétaire comprise
([`LICENSE-EXCEPTION-PLUGINS.md`](LICENSE-EXCEPTION-PLUGINS.md)).

Les dépendances gardent leur licence : FFmpeg en LGPL (lié dynamiquement), polices de `crates/graphics/fonts` en OFL.

## Marque

Le nom « Bobine » et son logo ne sont pas sous licence libre. Un fork distribué change de nom et retire le logo :
voir [`TRADEMARKS.md`](TRADEMARKS.md).

## Contribuer

Les signalements de bugs et les idées sont bienvenus dans les issues. Le code extérieur est accepté sur invitation,
après discussion et signature d'un accord de contribution (CLA), qui n'est pas encore en place : voir
[`CONTRIBUTING.md`](CONTRIBUTING.md).

<br>

<div align="center">
<sub>Bobine est le nom du produit ; <code>editor</code> reste le nom de code dans le code.</sub>
</div>
