# codexguidance

Installs the maintained Claude instruction chain for Codex: it builds `~/.codex/AGENTS.md` and Codex's
skills and settings from the same chain Claude loads, previews and repairs what it owns, and
leaves everything else as it is. home-sync runs it on every home PC, and agent-guidance is the
standalone installer. It reads the shares through [netfs](https://forgejo.romaine.life/romaine-life/netfs).

It was agent-tools' `codexguidance` package until shared packages got repositories of their own
([AGT-85](https://openproject.home.romaine.life/wp/AGT-85),
[AHT-258](https://openproject.home.romaine.life/wp/AHT-258)).

## Using it

```text
require forgejo.romaine.life/romaine-life/codexguidance v0.1.0
```

```go
import "forgejo.romaine.life/romaine-life/codexguidance"

plan, err := codexguidance.Build(codexguidance.Options{...})
```

## Testing

`go test ./...`, on temporary folders.

## Shipping

A library: the `release-module` topic in
[pipeline-templates](https://forgejo.romaine.life/romaine-life/pipeline-templates)' `fleet.json`
tags each merge that changes the code, and every fleet repository whose `go.mod` requires it
gets a take-up. Forgejo pushes it to its public GitHub copy, which `proxy.golang.org` serves to
builds outside CI.
