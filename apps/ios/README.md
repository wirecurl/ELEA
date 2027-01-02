# Elea for iOS

A native SwiftUI app, GPL-3.0-only. It needs iOS 26 or newer. It is being built: signing in, the timeline, the view of
single photos and videos, albums, people, the search, the backup, the settings and laying looks and presets on a photo
are there; the rest of editing and sharing not yet.

- `Elea`: the app. `Session` holds who is signed in, `Backup` sends the photos of the phone, `Feature` has the pages,
  `UI` the theme, the components and the tab bar.
- `Uploads`: the extension that sends new photos while the app is closed; `Shared`: what it has in common with the app.
- `Engine`: the Swift package around the local library `crates/library`. `scripts/engine.sh` builds `crates/ios` into it
  and writes its Swift side; neither is checked in.
- `EleaTests`, `EleaUITests`: the tests, in the simulator.

Building needs a Mac with Apple silicon and Xcode 27 with its Metal toolchain (`xcodebuild -downloadComponent
MetalToolchain`), and Rust through mise.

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

## TestFlight

On a Mac, in a git checkout with the team in `Config/Local.xcconfig`:

- `scripts/testflight.sh archive`: build the app; needs no key.
- `scripts/testflight.sh export`: sign it for TestFlight and have Apple validate it; sends nothing.
- `scripts/testflight.sh upload`: send that build, which internal testers get at once. It takes only a validated build of
  the commit that is checked out.

The last two want an App Store Connect API key in the environment, kept outside the repository: `ASC_KEY_ID`,
`ASC_ISSUER_ID` and `ASC_KEY_PATH`, the file `AuthKey_<ASC_KEY_ID>.p8`. With it Xcode registers the id of the extension
and signs with the certificate Apple keeps for the team, so this works over SSH as well. The app itself has to exist in
App Store Connect, where the API cannot create one.

The build number is the minute of the build in UTC. An app with the same id and team that was installed from Xcode is
updated in place.

What is stated to Apple has to stay true:

- `Shared/PrivacyInfo.xcprivacy` says that nothing is collected, and why settings, dates of files and free space are
  read.
- Encryption is asked for with each build, because the app does not answer in its `Info.plist`. It brings its own TLS
  (rustls with AWS-LC) for HTTPS and hashes files with SHA-256: standard algorithms in addition to those of the system,
  none of its own. That is not the exemption for apps that use only the encryption of iOS. Apple wants the French
  declaration for it once the app is in the App Store in France.
  The answer holds as long as the encryption stays the same. `archive` stops when the crates for it differ from
  `Config/encryption.txt`, but sees only those that call themselves `cryptography`. Another library or algorithm,
  end-to-end encryption and a release in the App Store need a new decision by the owner of the account, and only then a
  new list.
