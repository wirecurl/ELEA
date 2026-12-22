use std::path::{Path, PathBuf};

fn main() {
    cxx_build::bridge("src/lib.rs")
        .include("include")
        .std("c++20")
        // GCC misreads the generated `rust::Vec` constructors, which pass `this` before it is
        // initialised by design.
        .flag_if_supported("-Wno-maybe-uninitialized")
        .compile("bridge-cxx");
    println!("cargo:rerun-if-changed=src/lib.rs");
    println!("cargo:rerun-if-changed=include/bridge/events.h");
    println!("cargo:rerun-if-changed=include/bridge/browser.h");

    // The app's CMake build cannot know cargo's output directory, so it names a place for the
    // generated headers.
    println!("cargo:rerun-if-env-changed=ELEA_CXXBRIDGE_DIR");
    if let Some(destination) = std::env::var_os("ELEA_CXXBRIDGE_DIR") {
        let out = PathBuf::from(std::env::var_os("OUT_DIR").expect("cargo sets OUT_DIR"));
        copy_tree(&out.join("cxxbridge/include"), Path::new(&destination)).expect("copying the generated headers");
    }
}

// Copies files, following the symbolic links cxx-build places in its include directory.
fn copy_tree(from: &Path, to: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(to)?;
    for entry in std::fs::read_dir(from)? {
        let entry = entry?;
        let target = to.join(entry.file_name());
        if std::fs::metadata(entry.path())?.is_dir() {
            copy_tree(&entry.path(), &target)?;
        } else {
            std::fs::copy(entry.path(), target)?;
        }
    }
    Ok(())
}
