# ha-apps

Home Assistant app repository. In Home Assistant: Settings → Apps → App Store → ⋮ → Repositories →
`https://github.com/lansidev/ha-apps`.

| App | Purpose |
|-----|---------|
| [`listyeet`](listyeet/) | CalDAV todo list sorted by categories and subcategories |
| [`spire-mtls-proxy`](spire-mtls-proxy/) | spire-agent (x509pop) + ghostunnel: SPIFFE mTLS endpoint in front of Home Assistant Core |

The Supervisor builds the apps on the device. An update only shows up when `version` in the app's `config.yaml`
changes; the workflow `bump-version` raises it after every change on `main`.
