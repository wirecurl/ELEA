use std::io::Write;
use std::path::Path;
use std::process::{Command, Stdio};

/// Writes a script that can be run at once. Another process does it: what this one has open for writing, so has each
/// that another test starts at that moment until it becomes its program, and Linux runs no file that is still written.
pub fn write(path: &Path, script: &str) {
    let mut writer = Command::new("sh")
        .args(["-c", r#"cat > "$0" && chmod 755 "$0""#])
        .arg(path)
        .stdin(Stdio::piped())
        .spawn()
        .expect("a shell");
    writer.stdin.take().expect("a pipe").write_all(script.as_bytes()).expect("written");
    assert!(writer.wait().expect("it ends").success());
}
