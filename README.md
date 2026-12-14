# vercheck

Outil CLI Linux écrit en Rust pour détecter et afficher rapidement les versions du système, des outils de développement et des logiciels installés.

## Fonctionnalités

- **Exécution asynchrone en parallèle** (`tokio` + `futures`) avec **timeout strict de 3 secondes** par commande (`kill_on_drop`) pour éviter tout blocage.
- **Informations système** : version du noyau Linux (`uname -r`) et distribution (`/etc/os-release`).
- **Outils CLI par défaut** : `git`, `python3`, `node`, `npm`, `docker`, `gcc`, `rustc`, `cargo`, `go`, `curl`, `bash`, `code`.
- **Logiciels installés (`--apps` / `-a` / `--software`)** : détecte en parallèle les applications natives (`.desktop` visibles résolues via `rpm`, `dpkg`/`dpkg-query` ou `pacman`), les applications **Flatpak** et **Snap**.
- **Extensible via TOML** : ajoutez ou surchargez des outils dans `vercheck.toml` (chargé automatiquement s'il existe, ou via `--config`).
- **UX soignée & automatisable** : spinner animé + tableaux alignés et colorés en terminal, ou sortie JSON pure sur `stdout` via `--json`.

## Prérequis

- Linux
- Toolchain Rust (`rustc` + `cargo`)

## Compilation

```bash
cargo build --release
```

Le binaire est généré dans `target/release/vercheck`.

## Utilisation

```bash
# Analyse standard (système + outils CLI par défaut)
cargo run

# Inclure les logiciels installés (paquets natifs, Flatpak, Snap)
cargo run -- --apps
cargo run -- -a

# Sortie JSON uniquement sur stdout (sans spinner ni tableau)
cargo run -- --json
cargo run -- --apps --json

# Utiliser un fichier de configuration personnalisé
cargo run -- --config vercheck.toml.example

# Aide et version
cargo run -- --help
cargo run -- --version
```

## Configuration (`vercheck.toml`)

Copiez `vercheck.toml.example` vers `vercheck.toml` pour personnaliser ou étendre la liste des outils :

```toml
# Conserver la liste par défaut en plus des outils ci-dessous (true par défaut)
include_defaults = true

[[tools]]
name = "java"
command = "java"
args = ["-version"]
regex = 'version "([^"]+)"'
```

## Tests & qualité

```bash
cargo test
cargo clippy --all-targets -- -D warnings
cargo fmt --check
```

## Architecture

```text
src/
├── main.rs      # Point d'entrée, parsing CLI (clap), orchestration et sortie JSON/UI
├── models.rs    # Structures partagées (ToolSpec, CheckStatus, CheckResult, SystemReport)
├── config.rs    # Outils par défaut & chargement/fusion de vercheck.toml
├── detector.rs  # Détection système et outils CLI en parallèle avec timeout
├── apps.rs      # Détection des logiciels installés (rpm/dpkg/pacman, flatpak, snap)
└── ui.rs        # Spinner indicatif et tableaux colorés (comfy-table + colored)
```
