# ha-apps

Home-Assistant-App-Repository: jeder Ordner mit `config.yaml` ist eine App. Der Supervisor baut das `Dockerfile` auf dem Gerät. App-spezifische Hinweise stehen in `<app>/AGENTS.md`.

## Release

HA bietet ein Update nur an, wenn sich `version` in `<app>/config.yaml` ändert. Jede Änderung, die aufs Gerät soll, erhöht die Version im selben Commit.

- Bisher: Patch für jede Änderung (auch `feat`), Minor für größere neue Funktionen (z. B. 0.2.0 Unterkategorien, 0.3.0 Import/Export und Zusammenführen).
- **listyeet**: die Version steht an drei Stellen, alle gleich hochzählen: `listyeet/config.yaml`, `listyeet/Cargo.toml` und der Eintrag `name = "listyeet"` in `listyeet/Cargo.lock`. Das `Dockerfile` baut mit `--locked`; eine veraltete `Cargo.lock` bricht den Build auf dem Gerät ab. `cargo test --locked` prüft das lokal.
- Für Nutzer sichtbares Verhalten gehört in die `README.md` der App.
- Commit: Conventional Commits mit der App als Scope, Stichpunkte im Body, letzter Stichpunkt die Version:

  ```
  feat(listyeet): input bar for new todos

  - …
  - Version 0.3.6
  ```

- Nach dem Push auf `main`: in HA App Store → ⋮ → Nach Updates suchen → Aktualisieren. Der Build auf dem Gerät dauert einige Minuten.
