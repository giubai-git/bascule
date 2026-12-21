# Bascule

*[English](README.md) · Français*

[![OpenSSF Scorecard](https://api.scorecard.dev/projects/github.com/giubai-git/bascule/badge)](https://scorecard.dev/viewer/?uri=github.com/giubai-git/bascule)

**Bascule redémarre les ordinateurs sous NixOS après une mise à jour, au moment qui convient à leurs utilisateurs.**

Un ordinateur sous NixOS peut installer une mise à jour tout seul, mais la nouvelle version ne prend effet qu'au redémarrage. Sur un parc de postes partagés, peu de gens redémarrent d'eux-mêmes : les mises à jour, correctifs de sécurité compris, peuvent attendre des semaines.

Bascule fonctionne comme Windows Update. Il prévient qu'une mise à jour est prête et présente ses nouveautés. Chacun choisit quand redémarrer. Sans action de sa part, le poste redémarre de lui-même à l'échéance, jamais pendant les heures de travail et toujours après un avertissement.

<p align="center">
  <img src="docs/screenshots/pending.fr.png" width="440" alt="Fenêtre Mises à jour : Redémarrage nécessaire. NixOS 2026.12 est installé, redémarrage automatique vendredi 18 décembre à 18:00 (dans 4 jours). Boutons Redémarrer maintenant et Planifier. Nouveautés regroupées en Nouvelles fonctions, Améliorations et Corrections, chacune avec une courte explication ; heures d'activité de 8 h à 18 h, modifiables par l'utilisateur, lien vers l'historique des mises à jour.">
</p>

Ce fichier est une traduction de [`README.md`](README.md), qui fait foi. La spécification et le guide de contribution n'existent qu'en anglais.

## Ce que voient les utilisateurs

Quand une mise à jour est prête, l'application **Mises à jour** prévient par des notifications et une icône dans la barre du haut. Un clic ouvre sa fenêtre :

- **Redémarrage nécessaire** : la date du redémarrage automatique et les nouveautés de la version, regroupées par catégorie (nouvelles fonctions, améliorations, corrections…), chacune avec son explication et, s'il y en a un, un lien pour en savoir plus.
- **Planifier…** : choisir un moment qui convient, jusqu'à l'échéance, en deux clics (*Dans 1 heure*, *Ce soir*, *Demain 12:30*, ou n'importe quel jour et heure).
- **Éteindre suffit** : une mise à jour installée dans la journée s'applique à l'allumage du poste le lendemain matin.
- **Historique des mises à jour** : les versions installées sur le poste, avec leurs notes.

Jusqu'au redémarrage :

- **Une icône d'état** dans la barre du haut, tant qu'une mise à jour attend. Au survol, elle indique l'heure du redémarrage ; son menu propose *Redémarrer maintenant*, *Planifier…* et *Ouvrir Mises à jour*. Elle change d'aspect le dernier jour, puis dans les dernières minutes.
- **Des rappels** (notifications) avec les boutons *Redémarrer*, *Planifier* et *Plus tard* : toutes les 4 heures, puis toutes les heures le dernier jour (intervalle réglable par l'administrateur). Une fois le redémarrage planifié, une seule notification confirme l'heure, et les rappels s'arrêtent.
- **Dernier avertissement** : 15 minutes (par défaut) avant un redémarrage automatique, une notification urgente demande d'enregistrer son travail ; une dernière arrive 1 minute avant.
- **Après le redémarrage**, une notification indique que le poste est à jour et liste les nouveautés.

<table>
  <tr>
    <td align="center"><img src="docs/screenshots/schedule.fr.png" width="260" alt="Fenêtre Planifier le redémarrage : au plus tard vendredi 18 décembre à 18:00. Raccourcis Dans 1 heure, Ce soir 18:00, Demain 12:30 ; champs jour et heure ; boutons Annuler et Planifier."><br><sub>Choisir le moment</sub></td>
    <td align="center"><img src="docs/screenshots/urgent.fr.png" width="260" alt="Fenêtre Mises à jour peu avant l'échéance : redémarrage automatique aujourd'hui à 10:22 (dans 10 minutes), seul le bouton Redémarrer maintenant reste."><br><sub>10 minutes avant l'échéance</sub></td>
    <td align="center"><img src="docs/screenshots/history.fr.png" width="260" alt="Historique des mises à jour : NixOS 2026.11 planifié, 2026.10 redémarrage de nuit, 2026.09 redémarrage manuel, avec leurs dates."><br><sub>Historique des mises à jour</sub></td>
    <td align="center"><img src="docs/screenshots/hours.fr.png" width="260" alt="Fenêtre Heures d'activité : le poste ne redémarre jamais automatiquement pendant ces heures, 18 heures au maximum, jusqu'à 22 h au plus tard. Début 8 h, Fin 18 h ; bouton Rétablir la valeur par défaut ; boutons Annuler et Enregistrer."><br><sub>Heures d'activité choisies par l'utilisateur</sub></td>
  </tr>
</table>

L'application ne fait qu'informer : la fermer n'empêche pas le redémarrage. Elle suit la langue du poste (français ou anglais).

## Ce qu'y gagnent les administrateurs

- **Une échéance que vous fixez**, par exemple 7 jours après la mise à jour, plus tôt pour un correctif de sécurité.
- **Des heures d'activité** (par exemple de 8 h à 18 h) : jamais de redémarrage automatique pendant celles-ci.
- **Le redémarrage de nuit** des postes que personne n'utilise : la plupart des mises à jour passent inaperçues.
- **Pas de surprise au retour de congés** : un délai de grâce après une longue absence.
- **La sûreté d'abord** : avant de forcer un redémarrage, Bascule vérifie que la nouvelle version peut démarrer. Si un poste n'arrive pas à la démarrer, Bascule cesse de forcer les redémarrages sur ce poste et invite son utilisateur à contacter le support.
- **Un mode pilote** (observation) : rappels seulement, sans redémarrage forcé, le temps de vérifier le comportement sur quelques postes.
- **Un outil pour le support** : repousser l'échéance d'un poste, ou demander un redémarrage rapide, sur numéro de ticket.
- **Tout dans le journal du système**, prêt pour vos outils de supervision.
- **Rien d'envoyé sur le réseau**, aucune donnée personnelle conservée hors du poste.

## Prérequis

- NixOS en UEFI, démarré par **systemd-boot** ou **lanzaboote** (GRUB n'est pas pris en charge).
- nixpkgs 26.11 ou plus récent (systemd 262, libadwaita 1.5).
- Pour l'application : le bureau GNOME. L'icône d'état demande une extension AppIndicator. Sans bureau (serveurs, bornes), Bascule fonctionne sans interface.

Les conditions précises (ESP, XBOOTLDR, chiffrement du disque lié au TPM) sont dans les [détails techniques](#détails-techniques).

## Installation

Avec les flakes :

```nix
{
  inputs.bascule.url = "github:giubai-git/bascule";
  outputs = { nixpkgs, bascule, ... }: {
    nixosConfigurations.poste = nixpkgs.lib.nixosSystem {
      modules = [ bascule.nixosModules.bascule ./configuration.nix ];
    };
  };
}
```

Sans flakes ([npins](https://github.com/andir/npins), niv) :

```sh
npins add github giubai-git bascule --branch main
```

```nix
{ sources, ... }:
{
  imports = [ (import sources.bascule).nixosModules.bascule ];
}
```

## Configuration

```nix
services.bascule = {
  enable = true;
  ui.enable = true;                              # l'application Mises à jour (par défaut avec GNOME)
  reboot = {
    maxDeferral = "7d";                          # redémarrage forcé 7 jours après la mise à jour (ou en secondes)
    activeHours = { start = 8; end = 18; };      # imposées ; sans réglage : 8 h-18 h, modifiables par l'utilisateur
    enforce = false;                             # mode pilote pour commencer
  };
  support.groups = [ "support-postes" ];         # leurs membres peuvent utiliser basculectl extend / reboot-soon
  release = {                                    # affiché dans la fenêtre
    version = "2026.12";
    notes = [
      "Nouveau fond d'écran."                    # forme courte : un titre
      {
        title = "Liens de réunion Teams";
        description = "Un lien de réunion reçu par courriel s'ouvre maintenant dans Teams.";
        category = "improvement";                # new, improvement, fix, security ou removed
        url = "https://intranet.example.org/nouveautes/teams";
      }
    ];
    detailsUrl = "https://intranet.example.org/nouveautes/2026.12";
    allowedUrlPrefixes = [ "https://intranet.example.org/" ];
    learnMore = true;                            # false : aucun bouton « En savoir plus »
  };
};
```

Jusqu'à 10 notes, chacune un simple titre, ou un titre avec une description, une catégorie et son propre lien « En savoir plus » ; la fenêtre les regroupe par catégorie. Écrivez-les dans la langue des utilisateurs : elles sont affichées telles quelles, en texte brut, et les liens ne sont acceptés que dans `url` et `detailsUrl`, dans les préfixes autorisés. `learnMore = false` retire tous les boutons « En savoir plus », par exemple sur des postes sans accès à l'intranet. Toutes les options et leurs valeurs par défaut sont décrites dans [`nix/module.nix`](nix/module.nix). Une configuration non prise en charge ou dangereuse est refusée à la construction du système.

## Détails techniques

### Composants

- **Démon `basculed`** (Rust, utilisateur système sans privilège, environ 8 Mo de mémoire) : détecte la génération en attente avec `bootctl`, calcule l'échéance (heures d'activité, échéance de sécurité, délai de grâce après une absence) et programme le redémarrage auprès de logind, qui l'exécute même si le démon s'arrête. Il contrôle que la nouvelle génération peut démarrer (image, noyau, initrd ; politique TPM avec lanzaboote), redémarre la nuit les postes libres et offre un mode observation pour un pilote.
- **Application « Mises à jour »** (Updates ; Python, GTK 4, libadwaita) : fenêtre, rappels progressifs, alerte urgente 15 min avant, icône d'état, planification, historique, nouveautés.
- **`basculectl`** (Rust) : état, historique et réglages (texte ou JSON) ; dérogation et redémarrage rapide pour un groupe de support.
- **Interface D-Bus** `fr.giubai.Bascule1`, droits limités par polkit. C'est le contrat entre le démon et l'application.

Configurations types (en anglais ; pilote, postes de bureau, borne, mise à jour de sécurité, démon seul) : [`docs/configurations.md`](docs/configurations.md).

Spécification complète (en anglais) : [`docs/specification.md`](docs/specification.md) (sommaire, découpée par sujet). Visite du code (en anglais) : [`ARCHITECTURE.md`](ARCHITECTURE.md).

### Prérequis précis

- systemd-boot avec l'ESP seule (sans XBOOTLDR), ou lanzaboote.
- ESP déclarée dans `fileSystems` ; pas de `boot.initrd.secrets` si le module rend l'ESP lisible (option `boot.espAccess`, activée par défaut).
- Disque chiffré lié au TPM sans lanzaboote : aucun contrôle TPM possible, garder `reboot.enforce = false`.

### Langues

L'application, son fichier `.desktop`, la fiche AppStream, les messages polkit, le catalogue du journal (`journalctl -x`) et `basculectl` sont en anglais, avec une traduction française choisie selon la langue de la session (`LANGUAGE`, `LC_ALL`, `LC_MESSAGES`, `LANG`). Les messages du journal du démon et la spécification sont en anglais seulement. Pour ajouter une langue : voir [`CONTRIBUTING.md`](CONTRIBUTING.md).

### Sécurité

Le démon n'a ni droits root ni capacités : polkit lui accorde seulement la programmation d'un redémarrage, des verrous différés sur la veille et l'arrêt, et le lancement de sa minuterie de réveil. Les réglages viennent d'un seul fichier du store Nix ; les notes de version sont affichées en texte brut ; les liens sont limités aux préfixes autorisés. Détails : spécification, §9. Pour signaler une vulnérabilité : [`SECURITY.md`](SECURITY.md).

### Données personnelles

Bascule ne conserve aucune donnée personnelle hors du poste et n'envoie rien sur le réseau. Le journal du système enregistre l'UID de la personne qui planifie ou annule un redémarrage, ainsi que l'UID et le numéro de ticket des actions du support ; le motif du support se limite à un numéro de ticket, aucun nom ne peut donc arriver dans le journal. L'historique des mises à jour et le fichier d'état par utilisateur ne contiennent aucune donnée personnelle. La durée de conservation du journal est fixée par l'hôte (`MaxRetentionSec` de journald) : choisissez-la avec votre délégué à la protection des données. Détails pour le registre des traitements : spécification, §9.1.

### Accessibilité

L'application utilise les composants standard de GTK 4 et libadwaita : tout fonctionne au clavier, le lecteur d'écran (Orca) reçoit un nom pour chaque champ, aucune information ne repose sur la seule couleur, et les réglages de contraste élevé et de grands textes s'appliquent. Référence : EN 301 549, chapitre 11 (logiciels). Voir la spécification, §4.2.

## Comment ce projet est réalisé

Tout le code, les tests et la documentation de Bascule ont été écrits par une IA, Claude (Anthropic), à partir des spécifications et des décisions d'Anthony Bailly, qui relit chaque changement, le teste sur de vrais postes, puis signe et fusionne chaque commit. Les tests, le fuzzing, les tests de mutation et les audits de la CI existent en partie pour cette raison. Détails : [`AI.md`](AI.md) (en anglais).

## Contribuer

Construction, tests, traductions, captures d'écran et publication des versions : [`CONTRIBUTING.md`](CONTRIBUTING.md) (en anglais). Changements entre versions : [`CHANGELOG.md`](CHANGELOG.md).

## Licence

GNU GPL version 3 ou toute version ultérieure (`GPL-3.0-or-later`), © 2026 Anthony Bailly. Voir [`LICENSE`](LICENSE). Les licences des caisses Rust intégrées aux binaires sont dans [`THIRD-PARTY-LICENSES`](THIRD-PARTY-LICENSES), installé avec le paquet dans `share/doc/bascule`.
