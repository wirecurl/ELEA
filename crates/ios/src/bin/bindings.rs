//! Writes the Swift side of the bindings; `apps/ios/scripts/engine.sh` runs it.

fn main() {
    uniffi::uniffi_bindgen_swift();
}
