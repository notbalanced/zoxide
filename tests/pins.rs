//! End-to-end tests for pins.

use std::fs;
use std::path::Path;

use assert_cmd::Command;

fn zoxide(root: &Path) -> Command {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_zoxide"));
    cmd.env("_ZO_DATA_DIR", root.join("data")).current_dir(root);
    cmd
}

#[test]
fn query_pin_only_matches_exact_names() {
    let root = tempfile::tempdir().unwrap();
    fs::create_dir(root.path().join("target")).unwrap();
    zoxide(root.path()).args(["pin", "Todo", "target"]).assert().success();
    zoxide(root.path()).args(["add", "target"]).assert().success();

    zoxide(root.path()).args(["query", "--pin", "todo"]).assert().success();
    zoxide(root.path()).args(["query", "--pin", "target"]).assert().code(1).stdout("").stderr("");
    zoxide(root.path()).args(["query", "target"]).assert().success();
}

#[cfg(unix)]
#[test]
fn bash_pin_wins_over_local_directory() {
    let root = tempfile::tempdir().unwrap();
    let root = root.path().canonicalize().unwrap();
    for dir in ["target", "work/todo", "work/other"] {
        fs::create_dir_all(root.join(dir)).unwrap();
    }
    zoxide(&root).args(["pin", "todo", "target"]).assert().success();

    let bin_dir = Path::new(env!("CARGO_BIN_EXE_zoxide")).parent().unwrap();
    let path = format!("{}:{}", bin_dir.display(), std::env::var("PATH").unwrap());
    for (arg, expected) in [
        ("todo", "target"),
        ("./todo", "work/todo"),
        ("todo/", "work/todo"),
        ("other", "work/other"),
        ("..", ""),
    ] {
        let script = format!("eval \"$(zoxide init bash)\"; z {arg}; printf %s \"$PWD\"");
        Command::new("bash")
            .args(["--noprofile", "--norc", "-eu", "-o", "pipefail", "-c", &script])
            .env("PATH", &path)
            .env("_ZO_DATA_DIR", root.join("data"))
            .current_dir(root.join("work"))
            .assert()
            .success()
            .stdout(root.join(expected).to_str().unwrap().trim_end_matches('/').to_string())
            .stderr("");
    }
}
