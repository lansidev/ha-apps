# listyeet

Release und Versionen: siehe `../AGENTS.md`.

## Lokale Entwicklung

`compose.yaml` startet Radicale als CalDAV-Server und listyeet aus dem gemounteten Quellcode (`cargo run` in `rust:1-alpine`):

```sh
docker compose up -d            # listyeet: http://localhost:8099/, Radicale: http://localhost:5232/ (Login dev:dev)
docker compose restart listyeet # nach jeder Änderung an src/, auch index.html (per include_str! eingebunden)
docker compose logs -f listyeet
docker compose down -v          # alles zurücksetzen: Todos, Regeln, Build-Cache
```

- Auf diesem Mac läuft Docker in colima, ohne Compose-Plugin: `colima ssh -- docker compose …` im Ordner `listyeet/`. colima mountet das Home-Verzeichnis unter demselben Pfad.
- Der erste Build dauert ~35 s. Danach ist listyeet ~2 s nach `restart` wieder da (Target und Cargo-Registry liegen in Volumes).
- `network_mode: host` ist nötig: listyeet antwortet nur auf Loopback und den Ingress-Proxy 172.30.32.2 (`allowed()` in `src/main.rs`). Über einen veröffentlichten Port käme die Anfrage vom Bridge-Gateway und bekäme 403. Mit Host-Netz leitet colima den Port per SSH auf 127.0.0.1 in der VM weiter.
- `/data/options.json` steht inline in `compose.yaml` (`configs.options`), die Regeln (`/data/listyeet.json`) liegen im Volume `data`.
- `radicale-init` legt die Liste `/dev/list/` per `MKCALENDAR` an (201, bei jedem weiteren Start 405/409).
- Sync läuft alle 15 s und direkt nach jeder Aktion in der UI.

Testdaten:

```sh
# Regeln setzen (dasselbe JSON wie im Tab Import / Export)
curl -X PUT -H 'Content-Type: application/json' -d @rules.json http://localhost:8099/api/rules
# Todo anlegen wie ein anderer Client (z. B. Erinnerungen am iPhone): eigene UID, ohne Label
curl -u dev:dev -X PUT -H 'Content-Type: text/calendar' --data-binary @todo.ics http://localhost:5232/dev/list/todo1.ics
# Was listyeet auf den Server geschrieben hat
docker compose exec radicale sh -c 'cat /data/collections/collection-root/dev/list/*.ics'
```

Im Browser lässt sich die UI unter http://localhost:8099/ direkt bedienen. Ein Viewport von 390×760 entspricht einem iPhone.

## Grenzen: HA-iframe und iPhone

Unter localhost:8099 läuft listyeet nicht im iframe von HA. `window.frameElement` ist `null`, und HA schickt kein `home-assistant/properties`. Hamburger-Menü (narrow), Kiosk-Modus und das Hochrücken der Eingabeleiste über die Tastatur lassen sich deshalb nur in HA bzw. am iPhone prüfen. Was die HA-Seite dabei tut (`src/panels/app/ha-panel-app.ts` im HA-Frontend):

- Ingress ist same-origin: `window.parent`, `parent.visualViewport` und `window.frameElement` sind erreichbar.
- Das iframe hat `box-sizing: border-box` und als Padding die Safe-Area-Insets (Notch, Home-Indikator). `getBoundingClientRect()` des iframes schließt das Padding ein. Wer `handleSafeArea: true` in `home-assistant/subscribe-properties` schickt, bekommt kein Padding und muss die Insets selbst anwenden.
- `subscribe-properties` mit `kioskMode: true` blendet HAs eigene Leiste aus. HA antwortet mit `home-assistant/properties` (`narrow`, `route`, `safeAreaInsets`) und wiederholt das bei Größenänderungen.
- HA blendet das iframe nach dem Laden in 250 ms ein (Opacity-Transition). Die HA-iOS-App zeigt, was währenddessen gezeichnet wurde, erst nach der nächsten DOM-Änderung. Deshalb rendert listyeet bei `transitionend` neu.
- Die iPhone-Tastatur verkleinert das iframe nicht. Wie weit iOS die HA-Seite hochschiebt, steht in `parent.visualViewport`.

## Checks

```sh
cargo test --locked
cargo clippy --locked --all-targets # eine bekannte Warnung: type_complexity in den Tests von src/rules.rs
```
