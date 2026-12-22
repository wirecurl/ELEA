# Elea for Android

A native Kotlin and Compose app, GPL-3.0-only. It needs Android 10 or newer.

- `core`: the API client, plain Kotlin without Android, so its tests run on the JVM.
- `app`: the app.

Building needs the Android SDK, in `~/Android/Sdk` or where `ANDROID_HOME` points; mise brings Java and ktlint.

- `mise run android:check`: format check, lint, tests and build; part of `mise run check`.
- `mise run android:format`: format the code.
- `mise run android:install`: build the app and install it on the connected device or emulator.
