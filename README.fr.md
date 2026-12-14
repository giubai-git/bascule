# Reprise

*[English](README.md) · Français*

Redémarrage après mise à jour pour NixOS, à la manière de Windows Update : quand une nouvelle génération est prête à démarrer (installée par Comin, `nixos-rebuild boot` ou autre), Reprise prévient l'utilisateur, le laisse planifier, puis force le redémarrage après un délai, hors des heures d'activité, avec préavis. Il présente aussi les nouveautés de la version.

L'interface est en anglais, avec une traduction française choisie selon la langue du poste.

Ce fichier est une traduction de [`README.md`](README.md), qui fait foi. La spécification n'existe qu'en anglais.

## Fonctionnement

- **Démon `reprised`** (Rust, utilisateur système sans privilège, environ 8 Mo de mémoire) : détecte la génération en attente avec `bootctl`, calcule l'échéance (heures d'activité, échéance de sécurité, délai de grâce après une absence), programme le redémarrage auprès de logind, qui l'exécute même si le démon s'arrête. Contrôle de démarrabilité de la nouvelle génération (image, noyau, initrd ; politique TPM avec lanzaboote), redémarrage de nuit des postes libres, mode observation pour un pilote.
- **Application « Mises à jour »** (Updates ; Python, GTK 4, libadwaita) : fenêtre, rappels progressifs, alerte urgente 15 min avant, icône d'état, planification, historique, nouveautés. Elle ne décide rien : la fermer n'empêche pas le redémarrage.
- **`reprisectl`** (Rust) : état, historique et réglages (texte ou JSON) ; dérogation et redémarrage rapide pour un groupe de support.
- **Interface D-Bus** `fr.giubai.Reprise1`, droits limités par polkit.

Spécification complète (en anglais) : [`docs/specification.md`](docs/specification.md).

## Prérequis

- NixOS en UEFI avec **systemd-boot** (ESP seule, sans XBOOTLDR) ou **lanzaboote**. GRUB n'est pas pris en charge.
- systemd 262 ou plus ; libadwaita 1.5 ou plus pour l'application (nixpkgs 26.11).
- ESP déclarée dans `fileSystems` ; pas de `boot.initrd.secrets` si le module rend l'ESP lisible (option `boot.espAccess`, activée par défaut).
- Application : GNOME, avec une extension StatusNotifierItem (AppIndicator) pour l'icône d'état. Le démon seul fonctionne sans interface (serveurs, bornes).
- Disque chiffré lié au TPM sans lanzaboote : aucun contrôle TPM possible, garder `reboot.enforce = false`.

## Installation

Avec les flakes :

```nix
{
  inputs.reprise.url = "github:<organisation>/reprise";
  outputs = { nixpkgs, reprise, ... }: {
    nixosConfigurations.poste = nixpkgs.lib.nixosSystem {
      modules = [ reprise.nixosModules.reprise ./configuration.nix ];
    };
  };
}
```

Sans flake (npins, niv) :

```sh
npins add github <organisation> reprise --branch main
```

```nix
{ sources, ... }:
{
  imports = [ (import sources.reprise).nixosModules.reprise ];
}
```

## Configuration

```nix
services.reprise = {
  enable = true;
  ui.enable = true;
  reboot = {
    maxDeferral = 7 * 86400;                     # redémarrage forcé après 7 jours
    activeHours = { start = 8; end = 18; };      # jamais de redémarrage automatique pendant ces heures
    enforce = false;                             # mode observation pour commencer
  };
  support.group = "support-postes";              # reprisectl extend / reboot-soon
  release = {
    version = "2026.12";
    notes = [ "Nouveau navigateur par défaut." ];
    detailsUrl = "https://intranet.example.org/nouveautes/2026.12";
    allowedUrlPrefixes = [ "https://intranet.example.org/" ];
  };
};
```

Les options et leurs valeurs par défaut sont décrites (en anglais) dans [`nix/module.nix`](nix/module.nix). Les configurations non prises en charge ou dangereuses sont refusées à l'évaluation.

## Langues

- Application : catalogues gettext dans `po/` (domaine `reprise`), compilés à la construction dans `share/locale`. La langue suit la session (`LANGUAGE`, `LC_ALL`, `LC_MESSAGES`, `LANG`) ; l'anglais sert quand aucune traduction ne correspond.
- Fichiers `.desktop`, fiche AppStream et messages polkit : anglais avec entrées françaises (`[fr]`, `xml:lang="fr"`).
- Catalogue du journal (`journalctl -x`) : `reprise.catalog` (anglais) et `reprise.fr.catalog` (français).
- `reprisectl` : sortie en anglais, en français quand la locale est française. Messages du démon dans le journal et spécification : anglais seulement.
- Les notes de version (`release.notes`) sont affichées telles quelles : les écrire dans la langue des utilisateurs.

Ajouter une langue : copier `po/reprise.pot` en `po/<langue>.po`, le traduire, ajouter `<langue>` à `po/LINGUAS`. Après une modification des textes : `xgettext` (commande dans `docs/specification.md`, §4.7), puis `msgmerge -U po/fr.po po/reprise.pot`. `tests/test_i18n.py` échoue si un texte n'a pas de traduction française.

## Sécurité

Le démon n'a ni droits root ni capacités : polkit ne lui accorde que la programmation d'un redémarrage, des verrous différés de veille et d'arrêt, et le démarrage de sa minuterie de réveil. Les réglages viennent d'un seul fichier du store Nix ; les notes de version sont affichées en texte brut ; les liens sont limités aux préfixes autorisés. Détail : spécification, §9. Signaler une faille : [`SECURITY.md`](SECURITY.md).

## Données personnelles

Reprise ne garde aucune donnée personnelle hors du poste et n'envoie rien sur le réseau. Le journal système enregistre l'UID de la personne qui planifie ou annule un redémarrage, ainsi que l'UID et le numéro de ticket des actions du support ; le motif du support se limite à un numéro de ticket, aucun nom ne peut donc entrer dans le journal. L'historique des mises à jour et le fichier d'état de chaque utilisateur ne contiennent aucune donnée personnelle. La durée de conservation du journal est fixée par l'hôte (`MaxRetentionSec` de journald) : à choisir avec votre délégué à la protection des données. Détail pour le registre des traitements : spécification, §9.1.

## Accessibilité

L'application utilise les composants standard de GTK 4 et libadwaita : tout fonctionne au clavier, le lecteur d'écran (Orca) obtient un nom pour chaque champ, aucune information ne repose sur la seule couleur, et les réglages de contraste élevé et de grands textes s'appliquent. Référence : EN 301 549, chapitre 11 (logiciels). Voir la spécification, §4.2.

## Développement

```sh
nix develop                                  # outils aux versions du nixpkgs verrouillé (ceux de la CI)
nix build .#reprise .#reprise-gtk           # construit ; cargo test, pytest, validateurs .desktop, AppStream, XML
nix build .#checks.x86_64-linux.nixos        # test NixOS en machine virtuelle (KVM), test D-Bus compris
cd daemon && cargo fmt --check && cargo clippy --all-targets -- -D warnings && cargo deny check
REPRISE_UPDATE_INTROSPECTION=1 cargo test introspection   # après un changement voulu de l'interface D-Bus
ruff check . && ruff format --check . && mypy reprise
python -m pytest tests                       # application ; test D-Bus du binaire si python-dbusmock est présent
nix fmt                                      # formatage des fichiers Nix
nix flake update                             # une fois par mois : nouveau nixpkgs (flake.lock), puis CI
(cd daemon && cargo about generate --locked about.hbs -o ../THIRD-PARTY-LICENSES)   # après toute modification de Cargo.lock
```

Les variables `REPRISE_*` d'essai (bus de session, chemins, journal sur la sortie standard) sont ignorées quand le démon tourne sous systemd ; seule `REPRISE_BOOTCTL` est lue en production.

Organisation : `daemon/` (démon et `reprisectl`, Rust), `reprise/` (application, Python), `po/` (traductions), `nix/` (paquets, module NixOS et test NixOS), `data/` (D-Bus, polkit, catalogues du journal, icônes), `tests/` (application, intégration du démon sur bus simulé). Le contrat entre le démon et l'application est l'interface D-Bus `fr.giubai.Reprise1`.

## Publication

Réglages du dépôt (public) : règle (ruleset) sur `main` (demande de fusion obligatoire, contrôles exigés : les tâches de la CI, pas de réécriture forcée ni de suppression), règle sur les étiquettes `v*` (ni modification ni suppression), signalement privé de failles, analyse de secrets avec blocage à l'envoi, alertes Dependabot. Étiquettes de version annotées et signées (`git tag -s vX.Y.Z`, clé déclarée sur GitHub) ; les systèmes qui épinglent Reprise par npins figent l'empreinte du commit. Les commits écrits avec un assistant portent une mention `Co-authored-by`.

## Licence

MIT, © 2026 Anthony Bailly. Voir [`LICENSE`](LICENSE). Les licences des caisses Rust intégrées aux binaires sont dans [`THIRD-PARTY-LICENSES`](THIRD-PARTY-LICENSES), installé avec le paquet dans `share/doc/reprise`.
