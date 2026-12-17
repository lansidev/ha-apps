# ha-apps

Home-Assistant-App-Repository. In Home Assistant: Einstellungen → Apps → App Store → ⋮ → Repositories →
`https://github.com/lansidev/ha-apps`.

| App | Zweck |
|-----|-------|
| [`listyeet`](listyeet/) | CalDAV-Todo-Liste, sortiert nach Kategorien und Unterkategorien |
| [`spire-mtls-proxy`](spire-mtls-proxy/) | spire-agent (x509pop) + ghostunnel: SPIFFE-mTLS-Endpunkt vor Home Assistant Core |

Die Apps werden vom Supervisor auf dem Gerät gebaut. Ein Update erscheint nur, wenn sich `version` in der
`config.yaml` ändert.
