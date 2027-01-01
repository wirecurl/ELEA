# Elea for iOS

A native SwiftUI app, GPL-3.0-only. It needs iOS 26 or newer. It is being built: signing in, the timeline, the view of
single photos and videos, albums, the search, the backup and the settings are there; people, editing and sharing not
yet.

- `Elea`: the app. `Session` holds who is signed in, `Backup` sends the photos of the phone, `Feature` has the pages,
  `UI` the theme, the components and the tab bar.
- `Uploads`: the extension that sends new photos while the app is closed; `Shared`: what it has in common with the app.
- `Engine`: the Swift package around the local library `crates/library`. `scripts/engine.sh` builds `crates/ios` into it
  and writes its Swift side; neither is checked in.
- `EleaTests`, `EleaUITests`: the tests, in the simulator.

Building needs a Mac with Apple silicon and Xcode 27, and Rust through mise.

- `mise run ios:engine`: build the library; again after every change in Rust.
- `mise run ios:check`: format check, build and tests, on the simulator that `IOS_SIMULATOR` names; part of
  `mise run check` and skipped where there is no Xcode. CI has no Mac, so run it before every commit that touches the
  app or `crates/ios`.
- `mise run ios:format`: format the code.

One test signs in to a real server and out again, which leaves nothing behind there. It is skipped unless
`TEST_RUNNER_ELEA_TEST_SERVER`, `TEST_RUNNER_ELEA_TEST_USERNAME` and `TEST_RUNNER_ELEA_TEST_PASSWORD` are set.

The extension runs on a device only. For a device, put your team and a bundle id it may sign into `Config/Local.xcconfig`, which is not checked in:

```
DEVELOPMENT_TEAM = ABCDE12345
ELEA_BUNDLE_ID = com.example.elea
```

`node scripts/lucide-icons.mjs` writes the icons of Lucide that its list names into the asset catalog; it reads them
from the web app's packages (`pnpm install` in `apps/web`).
