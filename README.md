# Elea

A self-hosted photo library for a household, with a shared library the way Apple Photos does it, and clients for
desktop, web and phones.

Rules for changes: [CONTRIBUTING.md](CONTRIBUTING.md). Goals, design and the plan: [docs/concept.md](docs/concept.md).

## Layout

- `crates/server`: the server and its HTTP API
- `apps/web`: the web app

## Development

Needs [mise](https://mise.jdx.dev); it brings the toolchains and lefthook.

```sh
mise install
lefthook install
(cd apps/web && pnpm install)
mise run dev:api   # server on :8470
mise run dev:web   # web app on :5470, proxies /api to the server
mise run check     # format, lint, types, tests, build
```

## Licence

The server (`crates/server`) is licensed under the GNU AGPL 3.0, everything else under the GNU GPL 3.0. The texts
are in [LICENSES](LICENSES).
