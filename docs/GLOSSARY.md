# Glossary

Every spec, API, schema, and UI label in Operon must use these terms ([`GLOSSARY.json`](../GLOSSARY.json)).

| Term | Definition | Forbidden Aliases |
| :--- | :--- | :--- |
| **`workspace`** | Primary isolation boundary for accounts, data, and resources. | `tenant` |
| **`kernel`** | Runtime bridge exposing `workspace`, session, and `daemon` API to micro-apps. | — |
| **`host shell`** | Main app frame hosting navigation, layouts, and micro-apps. | — |
| **`micro-app`** | Feature module inside `host shell` using `kernel`. | — |
| **`daemon`** | Local background service (`opn`, `:8765`) running local SQLite, `browser session`s, and `job`s. | `local-bridge`, `Fleet Bridge`, `Desktop Bridge`, `fleet`, `Sandbox Fleet` |
| **`browser profile`** | Saved browser setup (fingerprint, `proxy`, extensions, profile folder). | `cloud fleet`, `fleet profiles` |
| **`browser session`** | Live Chromium process running for a `browser profile`. | — |
| **`browser driver`** | Versioned Chromium binary used to launch a `browser session`. | — |
| **`task`** | Automation unit assigned to a `browser profile` in local SQLite. | — |
| **`schedule`** | Plan defining when a `browser profile` runs assigned `task`s. | — |
| **`workflow`** | Saved automation flow graph run inside a `browser session`. | — |
| **`job`** | Queued or running execution created from a `task` or `workflow`. | — |
| **`proxy`** | Network endpoint (`HTTP`, `HTTPS`, `SOCKS5`) used by a `browser profile`. | — |
| **`device`** | Enrolled machine running the Operon `daemon`. | `device fleet`, `worker fleet`, `Cloud Fleet` |
| **`secret`** | Encrypted credential in Vault or local secret store (`{{secrets@name}}`). | — |
| **`plugin`** | Platform module (`identity`, `operon`, `vault`) registered in `system_plugins`. | — |
| **`ci suite`** | Verification group (`core`, `console`, `docker`, `glossary`) in `scripts/local-ci.mjs`. | — |
| **`ci step`** | Single command inside a `ci suite`. | — |
| **`ci log`** | Log file `~/.operon/logs/ci/ci-<suite>.log` and `.ci-cache.json`. | — |

> Build tools (`pnpm workspace`, `Cargo workspace`) keep their tool names; domain data uses `workspace` everywhere.
