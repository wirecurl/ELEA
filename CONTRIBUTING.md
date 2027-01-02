# Contributing

Elea: a self-hosted photo library for a household, with a shared library the way Apple Photos does it, and
clients for desktop, web and phones. These rules apply to every change.

## Stack

- `crates/`: Rust for everything below the user interface, a Cargo workspace. `crates/server` is the server
  (axum, tokio).
- `apps/web`: React, Vite, TanStack Router and Query, Tailwind, Paraglide.
- `apps/android`: Kotlin and Compose, built with Gradle. `core` holds what needs no Android.
- `apps/linux`: the desktop app, C++20 and Qt 6 Quick on the local library `crates/library`, bound through
  `crates/bridge` (`cxx`) and built with CMake and Corrosion. The timeline is a custom `QQuickItem`; everything
  else is QML on models in C++.
- `apps/ios`: Swift 6 and SwiftUI from iOS 26 on, on the local library `crates/library`, bound through `crates/ios`
  (UniFFI) and built with Xcode.
- `mise run check` runs format check, lint, types, tests and the build of everything. It must pass once for the very tip
  that goes to `main`: the hook before a push refuses any other. A part that passed before is not run again until
  something changes that touches it. That of the iOS app runs on a Mac; the lines it adds to `elea-checks` in the
  directory of git count in another clone as well.
- Before each commit `mise run check:changed` runs the same for what is staged and all that depends on it. Which path
  needs what is said in `scripts/checks.mjs`; a path it does not know needs everything.

## Language

- English is the language of the repository: code, identifiers, routes, API fields, database names, log
  messages, comments, commit messages, README, concept and docs.
- The interface is translated. Every user-facing text goes through Paraglide on the web, `qsTr()`/`tr()` on the
  desktop, string resources on Android and the string catalog on iOS, with English and German, never hard-coded. Both
  are complete; a key missing in one fails the tests, an unfinished desktop translation the check.
- The display name lives in one constant per codebase and in the docs.

## Safety of the library

- Nothing in a user's library changes unless a user asked for that exact change. Nothing is deleted permanently
  except through an explicit, confirmed action.
- Originals are never modified or overwritten.

## Quality

- No known bugs and no security shortcuts. What is not safe or not finished is said, not shipped.
- Strict typing: Rust without `unsafe` outside the `cxx` glue of `crates/bridge` and the export attributes of the glue
  for Java, WebAssembly and Swift, `crates/android`, `crates/web` and `crates/ios`, which contain no `unsafe` block,
  clippy (pedantic) warnings are errors; TypeScript strict on the web. No escape hatches (`unwrap` or `expect` on
  fallible input, `as` casts, `any`, `!`) without the reason next to it. C++ builds with `-Wall -Wextra -Wpedantic
  -Werror` and no C-style casts; QML passes `qmllint` without warnings. Kotlin, Android lint and Swift warnings are
  errors.
- Every row belongs to a library, and every query filters by the libraries the user may see. Secrets are
  encrypted at rest and never returned by the API or written to logs.
- Validate all input at the boundary. Outgoing requests to user-configured addresses are guarded against SSRF.
- New behaviour comes with tests that would catch it breaking: the edge cases and failure paths, not just the
  happy path. Migrations run up and down.
- No dead code, no speculative abstractions, no unused options, no compatibility layers for things that never
  shipped.
- Add a dependency only when it clearly earns its place.

## Buttons

These rules hold for every interface.

- **Navigation:** a floating pill of icons shows where one is (`TabBar` on Android, `FloatingBar` on iOS), never
  underlined tabs.
- **Actions** on what is shown are icons without a frame, at most four. Each has a name for screen readers, which
  holding or hovering shows. The rest is behind ⋮ with icon and word, what destroys something last.
- **The main step** of a page is its one filled button, with a word. Adding to a list begins with a plus at the top
  right.
- **Outlined chips** with a word only choose, they never do anything else. Information is text, not a button, though it
  may lead on.
- Deleting, revoking, dialogs and "Try again" keep their words.
- Exceptions: the bar of the viewer holds more than four, trash and info among them; the sidebar of the web and the
  dock of the desktop have words, and "Back" on the desktop bears the title of the page it leads to.

## Web UI

- Colours, radii, type and motion come from the design tokens, never one-off values.
- shadcn/ui on Base UI. Add components with the shadcn CLI; change them only to fit the density of the design
  (heights, paddings, sizes), not their structure or behaviour.
- Wherever shadcn/ui or Base UI has a component, use it: Select, Combobox, Date Picker, Dialog, Menu,
  Checkbox and the rest. Never a native `<select>`, `<input type="date">` or a hand-built replacement.
- Options are `{ value, label }`: the value is the stable key that is stored and sent (an id or enum), the
  label the translated text. Pass them as `items`, so the trigger shows the label and never the raw value.
- Light and dark are equal: every screen is checked in both.
- Keyboard first, the mouse always works. Motion is short and respects `prefers-reduced-motion`.
- `pnpm format` formats the code; lint fails on anything unformatted.

## Desktop UI

- Wherever Qt Quick Controls has a component, use it: menus, dialogs, text fields, switches, combo boxes.
  Take it in the look of the app (`AppMenu`, `AppDialog`, `AppTextField`, `AppSwitch`, `AppComboBox` and the rest);
  a test finds those that look as Qt draws them.
- Options carry a value and a label, as on the web; a control never shows the raw value.
- Words are drawn with `AppLabel`, which shows them as they are written. Qt takes a name for markup, fetches what it
  links to and drops an `&`; a test finds the texts and controls that would.
- Rendering stays within the frame budget of a 240 Hz display. `elea --bench` measures the timeline; a change
  that makes it slower says so in its commit message.

## Android UI

- Wherever Material 3 for Compose has a component, use it, coloured by the theme and never by one-off values.
- Light and dark are equal, and every control has a label for TalkBack.

## iOS UI

- Wherever SwiftUI has a component, use it, coloured by `Palette` and never by one-off values. Liquid Glass is for
  what floats above the content, such as the tab bar, not for the content itself.
- Texts and icons are named through the symbols Xcode generates (`Text(.signIn)`, `.lucideServer`), so a missing one
  does not compile.
- Light and dark are equal, every control has a label for VoiceOver, and text follows the size the user set.

## Comments

- Only what the code cannot say: a reason, a constraint, a trap. One or two precise lines.
- No comments that restate the code, narrate a change or mark sections.
- Docstrings where a module or public function needs explaining, short.

## Licences

- `crates/server`, and what only the server runs (`crates/map`, `crates/ml`, `crates/ml-protocol`), is
  AGPL-3.0-only. Everything else, including code shared with the server, is GPL-3.0-only, so clients do not fall
  under the AGPL. Each crate and package states its licence.

## Commits

- Small, focused commits: one logical change each, buildable on its own. Conventional Commits with a scope:
  `feat(tasks): group the list by status`.
- No mention of AI tooling anywhere: not in the message, not as author or co-author, no generated-with footers.
  The same holds for pull requests, issues, code and docs.
- Commit as the repository's configured git user. Commit or push only when asked.

## Releases

- The version of `crates/server` is that of the server and its image. Raise it in a commit of its own; semantic
  versioning, where before 1.0 a minor version may break what an earlier one did.
- Once CI is green for a commit on `main`, tag it `v<version>` and push the tag. `release.yml` then publishes
  `ghcr.io/wirecurl/elea`. A published version is never tagged anew.
