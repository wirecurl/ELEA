# Elea for Android

A native Kotlin and Compose app, GPL-3.0-only. It needs Android 10 or newer.

- `core`: the API client, signing in and the session, plain Kotlin without Android, so its tests run on the JVM.
- `store`: the local copy of what the account sees, its sync with the server, and what the phone can remove because the
  server has it.
- `backup`: finds the phone's photos and videos and uploads them, as it does what other apps share. What decides
  anything is plain Kotlin behind interfaces and tested on the JVM; the rest hands Android's media store and jobs to
  it.
- `app`: the app, with the notification and the home screen widget of the day's memories.

Building needs the Android SDK, in `~/Android/Sdk` or where `ANDROID_HOME` points; mise brings Java and ktlint.

- `mise run android:check`: format check, lint, tests and build; part of `mise run check`.
- `mise run android:format`: format the code.
- `mise run android:install`: build the app and install it on the connected device or emulator.

`node scripts/lucide.mjs heart map-pin` writes icons of Lucide as drawables; it reads them from the web app's packages
(`pnpm install` in `apps/web`). A new library goes on the licence page, into `Components` in `ui/settings/Licences.kt`.
