//! The command line must never launch the app on a typo: usage and a non-zero exit instead.

use std::process::{Command, Output, Stdio};
use std::time::{Duration, Instant};

/// Runs the binary, killing it (and failing) if it is still running after 20 s, which is what
/// "it launched the app" looks like.
fn oqo(args: &[&str]) -> Output {
    let mut child = Command::new(env!("CARGO_BIN_EXE_oqo"))
        .args(args)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let t = Instant::now();
    while child.try_wait().unwrap().is_none() {
        if t.elapsed() > Duration::from_secs(20) {
            child.kill().unwrap();
            panic!("oqo {args:?} did not exit: it launched the app");
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    child.wait_with_output().unwrap()
}

fn text(b: &[u8]) -> String {
    String::from_utf8_lossy(b).into_owned()
}

#[test]
fn help_prints_usage_and_exits_zero() {
    for flag in ["--help", "-h", "help"] {
        let o = oqo(&[flag]);
        assert!(o.status.success(), "{flag}");
        assert!(text(&o.stdout).contains("usage: oqo"), "{flag}");
    }
}

#[test]
fn unknown_flags_and_bad_values_fail_with_usage() {
    for args in [
        &["--bogus"][..],
        &["--secs"],
        &["--secs", "soon"],
        &["--vol", "loud", "--secs", "1"],
        &["--no-touch", "extra"],
        &["modules", "--x"],
        &["replay", "a.jsonl", "--bogus"],
        &["synth", "x.jsonl", "--nope"],
    ] {
        let o = oqo(args);
        assert_eq!(o.status.code(), Some(2), "{args:?}");
        let e = text(&o.stderr);
        assert!(
            e.contains("error:") && e.contains("usage: oqo"),
            "{args:?}: {e}"
        );
    }
}

#[test]
fn good_commands_still_work() {
    let o = oqo(&["modules"]);
    assert!(o.status.success());
    assert!(text(&o.stdout).contains("saw"));
}
