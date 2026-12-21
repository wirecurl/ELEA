# Elea

A self-hosted photo library for a household, with a shared library the way Apple Photos does it, and clients for
desktop, web and phones.

Rules for changes: [CONTRIBUTING.md](CONTRIBUTING.md). Goals, design and the plan: [docs/concept.md](docs/concept.md).

## Layout

- `crates/server`: the server and its HTTP API
- `crates/immich`: the Immich API client with its read-only guard, for the import
- `apps/web`: the web app

## Development

Needs [mise](https://mise.jdx.dev); it brings the toolchains and lefthook.

```sh
mise install
lefthook install
(cd apps/web && pnpm install)
mise run dev:api      # server on :8470
mise run dev:web      # web app on :5470, proxies /api to the server
mise run check        # format, lint, types, tests, build
mise run test:immich  # Immich client against a throwaway Immich in Docker
```

## Licence

The server (`crates/server`) is licensed under the GNU AGPL 3.0, everything else under the GNU GPL 3.0. The texts
are in [LICENSES](LICENSES).
