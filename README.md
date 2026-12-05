# codexguidance

> A library of [ordos](https://forgejo.romaine.life/ordos/ordos): ordos is its first consumer,
> and what ordos needs decides a change here. Repositories outside ordos use it too, from
> `forgejo.romaine.life/ordos/codexguidance`; what they need comes second.

Installs the maintained Claude instruction chain for Codex: it builds `~/.codex/AGENTS.md` and Codex's
skills and settings from the same chain Claude loads, previews and repairs what it owns, and
leaves everything else as it is. home-sync runs it on every home PC, and agent-guidance is the
standalone installer. It reads the shares through [netfs](https://forgejo.romaine.life/ordos/netfs).

It was agent-tools' `codexguidance` package until shared packages got repositories of their own
([AGT-85](https://openproject.home.romaine.life/wp/AGT-85),
[AHT-258](https://openproject.home.romaine.life/wp/AHT-258)).

## Using it

```text
require forgejo.romaine.life/ordos/codexguidance v0.1.0
```

```go
import "forgejo.romaine.life/ordos/codexguidance"

plan, err := codexguidance.Build(codexguidance.Options{...})
```

### Rust

The crate in `rust/` does the same in Rust, for agent-guidance and home-sync once they convert
([ATT-94](https://openproject.home.romaine.life/wp/ATT-94),
[ATT-52](https://openproject.home.romaine.life/wp/ATT-52)); the Go package stays until its last
Go user has.

```toml
codexguidance = { git = "https://forgejo.romaine.life/ordos/codexguidance", tag = "<the latest release tag>" }
```

```rust
let plan = codexguidance::build(codexguidance::Options { shell_config, profile_root, home_profile_root, codex_home })?;
let outcome = plan.reconcile(dry)?;           // Go's Plan.Reconcile; outcome is Go's Result
codexguidance::main(&args, &mut std::io::stdout())?; // Go's Main: flags, build, reconcile, JSON
```

It writes every file byte for byte as the Go does and fails with the Go's words: the manifest and
the printed result through [gojson](https://forgejo.romaine.life/ordos/gojson), paths
through [gopath](https://forgejo.romaine.life/ordos/gopath) (Go's `path/filepath`, by
netfs), the sources read through netfs as the Go reads them, Go's string functions (`Trim` included) and `%q`
through [gostrings](https://forgejo.romaine.life/ordos/gostrings), and Go's `os.Remove`,
`MkdirAll`, `CreateTemp` and `Rename` as Go makes them on Windows. `main` parses its flags with
[goflag](https://forgejo.romaine.life/ordos/goflag), Go's `flag` package, usage text
included.

What differs: a malformed `config.toml` in Codex's home is refused where the Go refuses it, but
the toml crate words the refusal its own way (`Codex config: toml: duplicate key` where go-toml
says `Codex config: toml: key a is already defined`). Where Go's map order would pick one of
two errors at random (two adapters without a skill, two bad paths in an old manifest), the
crate reports the first by name.

## Testing

`go test ./...` and `cargo test`, on temporary folders; `cargo test` runs the Go package's tests
carried over one for one.

The comparison with Go runs only when `CMP_DIR` names a scratch folder: `go test -run
'TestCompare' .` writes generated cases and Go's answers there, and `cargo test compare --
--nocapture --test-threads=1` runs the same cases through the crate at the same paths and
prints the counts and every difference. On 2026-12-03 (Go 1.26.4, Windows): 1,500 generated
chains and Codex homes through `Build` and `Reconcile` (766 reaching Codex's home, 591 of them
with skills, 235 removing an earlier run's files; the rest failing in each of the Go's ways)
and through `Main` and its flags, every answer Go's: the planned files, the results, the
errors, and Codex's home afterwards. 6,000 generated TOML documents through the config merge,
TOML 1.1 forms and mutations included: the same documents taken, the same text written, and
2,853 refused by both with the toml crate's words.

## Shipping

A library: the `release-module` topic in
[pipeline-templates](https://forgejo.romaine.life/romaine-life/pipeline-templates)' `fleet.json`
tags each merge that changes the code, and every fleet repository whose `go.mod` requires it
gets a take-up. Forgejo pushes it to its public GitHub copy, which `proxy.golang.org` serves to
builds outside CI.
