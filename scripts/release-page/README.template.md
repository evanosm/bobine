<div align="center">

<picture>
  <source media="(prefers-color-scheme: dark)" srcset=".github/page/banner-dark.svg">
  <img src=".github/page/banner-light.svg" width="100%" alt="Logo de Bobine sur une pellicule qui défile">
</picture>

# Bobine

**Le montage vidéo qui tourne sur ton ordinateur.**

Monter, sous-titrer et exporter : gratuit, en local, sans compte.<br>
L'agent prépare les coupes à ta place, et rien ne change sans ton accord.

[![Version](https://img.shields.io/github/v/release/{{REPO}}?style=flat-square&label=version&color=FF2E48)](https://github.com/{{REPO}}/releases/latest)
[![Téléchargements](https://img.shields.io/github/downloads/{{REPO}}/total?style=flat-square&label=t%C3%A9l%C3%A9chargements&color=1f1b1a)](https://github.com/{{REPO}}/releases)
[![Publiée le](https://img.shields.io/badge/publi%C3%A9e%20le-{{DATE_BADGE}}-1f1b1a?style=flat-square)](https://github.com/{{REPO}}/releases/tag/{{TAG}})

</div>

<br>

## Télécharger la {{VERSION}}

<table>
<tr>
<td width="33%" align="center" valign="top">
<br>
<img src=".github/page/os/macos.svg" height="40" alt=""><br>
<h3>macOS</h3>
<sub>Mac avec puce Apple<br>macOS 12 ou plus récent</sub><br><br>
{{MAC_BUTTONS}}
<br><br>
</td>
<td width="33%" align="center" valign="top">
<br>
<img src=".github/page/os/windows.svg" height="40" alt=""><br>
<h3>Windows</h3>
<sub>Windows 10 ou 11<br>64 bits</sub><br><br>
{{WINDOWS_BUTTONS}}
<br><br>
</td>
<td width="33%" align="center" valign="top">
<br>
<img src=".github/page/os/linux.svg" height="40" alt=""><br>
<h3>Linux</h3>
<sub>x86_64<br>pas encore testé en conditions réelles</sub><br><br>
{{LINUX_BUTTONS}}
<br><br>
</td>
</tr>
</table>

<p align="center"><sub>
<a href="https://github.com/{{REPO}}/releases/tag/{{TAG}}">Notes de la {{VERSION}}</a>
&nbsp;·&nbsp;
<a href="https://github.com/{{REPO}}/releases">Toutes les versions</a>
&nbsp;·&nbsp;
<a href="https://github.com/{{REPO}}/releases/tag/beta-channel">Canal bêta</a>
</sub></p>

### Fichiers par système

<details>
<summary><b>macOS</b>, puce Apple</summary>
<br>

{{MAC_TABLE}}

**Installer.** Ouvre le `.dmg` et glisse Bobine dans le dossier Applications.

**Premier lancement.** Si macOS refuse d'ouvrir une app venue d'Internet, fais un clic droit sur
Bobine, choisis « Ouvrir », puis confirme avec « Ouvrir ».

</details>

<details>
<summary><b>Windows</b>, 64 bits</summary>
<br>

{{WINDOWS_TABLE}}

**Installer.** Lance le `.exe` et suis l'installation. Pas besoin des droits administrateur.

**Premier lancement.** Si Windows affiche « Windows a protégé votre ordinateur », clique sur
« Informations complémentaires », puis sur « Exécuter quand même ».

</details>

<details>
<summary><b>Linux</b>, x86_64</summary>
<br>

{{LINUX_TABLE}}

**AppImage.** Rends le fichier exécutable, puis lance-le :

```sh
chmod +x Bobine_{{VERSION}}_amd64.AppImage
./Bobine_{{VERSION}}_amd64.AppImage
```

**Debian, Ubuntu.** Installe le paquet avec ses dépendances :

```sh
sudo apt install ./Bobine_{{VERSION}}_amd64.deb
```

</details>

<sub>Les fichiers `.sig` et `latest.json` servent aux mises à jour automatiques : inutile de les télécharger.</sub>

## Nouveautés de la {{VERSION}}

**{{TITLE}}**

{{SUMMARY}}

{{ITEMS}}

## Ce que fait Bobine

<table>
<tr>
<td width="50%" valign="top">

**Monter vite.** Pistes vidéo et audio, coupes au clavier, transitions, ralentis, fondus et
animations.

**Partir de ce qui est dit.** Tes rushes sont transcrits sur ton ordinateur. Cherche une phrase,
coupe les blancs en un geste.

**Sous-titrer.** Des sous-titres générés depuis la transcription, avec des mots qui s'allument au
rythme de la voix.

</td>
<td width="50%" valign="top">

**Soigner l'image et le son.** Effets, couleurs, réduction du bruit, égaliseur, table de mixage
et volume égal d'une vidéo à l'autre.

**Demander à l'agent.** Écris ce que tu veux : l'agent prépare le montage et te le montre. Tu
appliques ou tu annules.

**Garder tes vidéos chez toi.** Lecture, rendu, transcription et export tournent sur ta machine.

</td>
</tr>
</table>

## Mises à jour

Bobine vérifie les nouvelles versions au lancement et te propose de redémarrer. Chaque mise à
jour est signée : l'app refuse un fichier dont la signature ne correspond pas.

Pour recevoir les nouveautés avant tout le monde, coche **Fichier › Recevoir les versions bêta** dans l'app.

## Un problème, une idée ?

Dans l'app : menu **Aide › Envoyer un retour…**. L'app te montre tout ce qui part avec ton
message (version, système, fin du journal) avant l'envoi.

Sinon, ouvre une [issue](https://github.com/{{REPO}}/issues/new?labels=retour).

<br>

<div align="center">
<sub>Ce dépôt ne contient que les versions publiées (binaires signés et <code>latest.json</code>). Le code source est privé.<br>Page mise à jour automatiquement à chaque version.</sub>
</div>
