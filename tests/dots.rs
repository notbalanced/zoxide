//! Tests that `z ...` goes up multiple levels.
#![cfg(unix)]

use std::fs;
use std::path::Path;

use assert_cmd::Command;

#[test]
fn bash_dots_go_up_multiple_levels() {
    let root = tempfile::tempdir().unwrap();
    let root = root.path().canonicalize().unwrap();
    let start = root.join("a/b/c/d");
    fs::create_dir_all(&start).unwrap();

    let bin_dir = Path::new(env!("CARGO_BIN_EXE_zoxide")).parent().unwrap();
    let path = format!("{}:{}", bin_dir.display(), std::env::var("PATH").unwrap());
    for (command, expected) in [
        ("z ..", "a/b/c"),
        ("z ...", "a/b"),
        ("z ....", "a"),
        // A single jump, so `z -` goes all the way back.
        ("z ....; z -", "a/b/c/d"),
    ] {
        let script = format!("eval \"$(zoxide init bash)\"; {command}; printf %s \"$PWD\"");
        Command::new("bash")
            .args(["--noprofile", "--norc", "-eu", "-o", "pipefail", "-c", &script])
            .env("PATH", &path)
            .env("_ZO_DATA_DIR", root.join("data"))
            .current_dir(&start)
            .assert()
            .success()
            .stdout(root.join(expected).to_str().unwrap().to_string())
            .stderr("");
    }
}
