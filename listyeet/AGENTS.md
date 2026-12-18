# listyeet

Language, release and versions: see `../AGENTS.md`.

## Local development

`compose.yaml` starts Radicale as the CalDAV server and listyeet from the mounted source (`cargo run` in `rust:1-alpine`):

```sh
docker compose up -d            # listyeet: http://localhost:8099/, Radicale: http://localhost:5232/ (login dev:dev)
docker compose restart listyeet # after every change in src/, index.html included (embedded via include_str!)
docker compose logs -f listyeet
docker compose down -v          # reset everything: todos, rules, build cache
```

- On this Mac, Docker runs in colima without the Compose plugin: `colima ssh -- docker compose …` in `listyeet/`. colima mounts the home directory at the same path.
- The first build takes ~35 s. After that, listyeet is back ~2 s after `restart` (target and Cargo registry live in volumes).
- `network_mode: host` is required: listyeet only answers loopback and the ingress proxy 172.30.32.2 (`allowed()` in `src/main.rs`). Through a published port, the request would come from the bridge gateway and get 403. With host networking, colima forwards the port via SSH to 127.0.0.1 inside the VM.
- `/data/options.json` is inline in `compose.yaml` (`configs.options`); the rules (`/data/listyeet.json`) live in the `data` volume.
- `radicale-init` creates the list `/dev/list/` via `MKCALENDAR` (201, then 405/409 on every later start).
- From a worktree, `docker compose up -d` in `.worktrees/<feature>/listyeet` takes over the running stack: the compose project is named `listyeet` there too, so it recreates the listyeet container with that worktree's source and keeps the volumes (todos, rules, build cache). Run it in `listyeet/` of the main checkout again before removing the worktree.
- Sync runs every 15 s and right after every action in the UI.

Test data:

```sh
# set rules (same JSON as in the Import / export tab)
curl -X PUT -H 'Content-Type: application/json' -d @rules.json http://localhost:8099/api/rules
# add a todo like another client would (e.g. Reminders on the iPhone): own UID, no label
curl -u dev:dev -X PUT -H 'Content-Type: text/calendar' --data-binary @todo.ics http://localhost:5232/dev/list/todo1.ics
# what listyeet wrote to the server
docker compose exec radicale sh -c 'cat /data/collections/collection-root/dev/list/*.ics'
```

The UI at http://localhost:8099/ can be used directly in a browser. A 390×760 viewport matches an iPhone.

## Limits: HA iframe and iPhone

At localhost:8099, listyeet does not run inside HA's iframe: `window.frameElement` is `null` and HA sends no `home-assistant/properties`. The sidebar button (narrow), kiosk mode and lifting the input bar above the keyboard can therefore only be checked in HA or on the iPhone. What the HA page does there (`src/panels/app/ha-panel-app.ts` in the HA frontend):

- Ingress is same-origin: `window.parent`, `parent.visualViewport` and `window.frameElement` are accessible.
- The iframe has `box-sizing: border-box` and the safe-area insets (notch, home indicator) as padding. The iframe's `getBoundingClientRect()` includes that padding. An app sending `handleSafeArea: true` in `home-assistant/subscribe-properties` gets no padding and has to apply the insets itself.
- `subscribe-properties` with `kioskMode: true` hides HA's own bar. HA answers with `home-assistant/properties` (`narrow`, `route`, `safeAreaInsets`) and sends it again on resize.
- HA fades the iframe in over 250 ms after loading (opacity transition). The HA iOS app only shows what was painted during the fade after the next DOM change, so listyeet renders again on `transitionend`.
- The iPhone keyboard does not shrink the iframe. How far iOS scrolls the HA page up is in `parent.visualViewport`.

## Checks

```sh
cargo test --locked
cargo clippy --locked --all-targets # one known warning: type_complexity in the tests of src/rules.rs
```
