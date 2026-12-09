//! The runner's tests of itself, from end to end: these run the runner as
//! a person would, against the fake system (src/bin/fake.rs), and check
//! what it prints and its exit status. They need no QEMU. The scenarios
//! they use are in selftest/scenarios, and are not tests of the real
//! system.

use std::path::Path;
use std::process::Command;

/// What one run of the runner gave.
struct Ran {
    status: i32,
    stdout: String,
    stderr: String,
}

/// Run the runner with these arguments, with the fake as the system:
/// `how` is the fake's argument (src/bin/fake.rs), or empty.
fn runner_with(how: &str, dir: &str, args: &[&str]) -> Ran {
    // The command that starts the system is split at its spaces, and the
    // directory this was built in may have a space in its name. So run in
    // the directory the fake is in, and name it from there.
    let fake = Path::new(env!("CARGO_BIN_EXE_fake"));
    let name = fake.file_name().unwrap().to_str().unwrap();
    let scenarios = Path::new(env!("CARGO_MANIFEST_DIR")).join(dir);
    let out = Command::new(env!("CARGO_BIN_EXE_runner"))
        .current_dir(fake.parent().unwrap())
        .arg("--system")
        .arg(format!("./{name} {how}"))
        .arg("--scenarios")
        .arg(scenarios)
        .args(args)
        .env_remove("TEST_SYSTEM")
        .env_remove("TEST_TIME_SCALE")
        .output()
        .unwrap();
    Ran {
        status: out.status.code().unwrap(),
        stdout: String::from_utf8(out.stdout).unwrap(),
        stderr: String::from_utf8(out.stderr).unwrap(),
    }
}

fn runner(args: &[&str]) -> Ran {
    runner_with("", "selftest/scenarios", args)
}

/// Check that `text` has `want` in it, and show all of it if not.
#[track_caller]
fn has(text: &str, want: &str) {
    assert!(text.contains(want), "no {want:?} in:\n{text}");
}

#[test]
fn a_scenario_that_passes() {
    let r = runner(&["pass"]);
    assert_eq!(r.status, 0, "{}{}", r.stdout, r.stderr);
    assert!(r.stdout.starts_with("PASS pass ("), "{}", r.stdout);
    has(&r.stdout, "s)\n1 scenario: 1 passed, 0 failed\n");
    // Nothing but those two lines: no transcript for a pass.
    assert_eq!(r.stdout.lines().count(), 2, "{}", r.stdout);
}

#[test]
fn wrong_output_fails() {
    let r = runner(&["wrong"]);
    assert_eq!(r.status, 1);
    has(
        &r.stdout,
        "FAIL wrong: step 2 (line 8): expected \"goodbye\" within 1s\n",
    );
    // The transcript: what was read, and then what was there instead.
    has(&r.stdout, "  | Initializing fake ...\n");
    has(&r.stdout, "  | % echo hello\n");
    has(
        &r.stdout,
        "where the scenario was looking:\n  | hello\n  | % \n",
    );
    has(&r.stdout, "1 scenario: 0 passed, 1 failed\n");
}

#[test]
fn no_answer_fails_when_the_time_is_up() {
    let r = runner(&["hang"]);
    assert_eq!(r.status, 1);
    has(
        &r.stdout,
        "FAIL hang: step 2 (line 8): expected \"% \" within 1s\n",
    );
    has(
        &r.stdout,
        "where the scenario was looking:\n  | (nothing)\n",
    );
}

#[test]
fn the_time_scale_multiplies_the_limits() {
    let r = runner(&["--time-scale", "0.5", "hang"]);
    assert_eq!(r.status, 1);
    has(&r.stdout, "expected \"% \" within 0.5s\n");
}

#[test]
fn a_system_that_exits_part_way_fails_the_scenario() {
    let r = runner(&["exit"]);
    assert_eq!(r.status, 1);
    has(
        &r.stdout,
        "FAIL exit: step 2 (line 8): the system exited (exit status: 3) while \"% \" was expected\n",
    );
}

#[test]
fn text_that_must_be_absent_fails() {
    let r = runner(&["absent"]);
    assert_eq!(r.status, 1);
    has(
        &r.stdout,
        "FAIL absent: step 2 (line 7): \"not found\" appeared, and must not before step 3 (line 8)\n",
    );
}

#[test]
fn control_characters_are_made_visible() {
    let r = runner(&["garbage"]);
    assert_eq!(r.status, 1);
    has(&r.stdout, "  | ^[[1mbold^G \\xff\\xfe^@ caf\\xc3\\xa9^H\n");
}

#[test]
fn a_command_that_does_not_exist_is_not_a_test_failure() {
    let r = runner_with(
        "",
        "selftest/scenarios",
        &["--system", "./no-such-program", "pass"],
    );
    assert_eq!(r.status, 2);
    has(
        &r.stderr,
        "ERROR: cannot start the system: \"./no-such-program\": ",
    );
    assert!(!r.stdout.contains("FAIL"), "{}", r.stdout);
    assert!(!r.stdout.contains("passed"), "{}", r.stdout);
}

#[test]
fn a_system_that_exits_before_its_prompt_is_not_a_test_failure() {
    let r = runner_with("dies", "selftest/scenarios", &["pass", "wrong"]);
    assert_eq!(r.status, 2);
    has(
        &r.stdout,
        "ERROR: the system exited (exit status: 3) before the shell's first prompt\n",
    );
    // What it printed, and what it complained of, are both shown.
    has(&r.stdout, "  | Initializing fake ...\n");
    has(&r.stdout, "wrote as errors:\n  | fake: told to die\n");
    has(&r.stdout, "The command was: ./fake dies\n");
    assert!(!r.stdout.contains("FAIL"), "{}", r.stdout);
}

#[test]
fn a_system_that_prints_nothing_is_not_a_test_failure() {
    // The limit for starting is 60 seconds: this makes it 1.2.
    let r = runner_with(
        "silent",
        "selftest/scenarios",
        &["--time-scale", "0.02", "pass"],
    );
    assert_eq!(r.status, 2);
    has(&r.stdout, "ERROR: the system printed nothing in 1.2s\n");
    assert!(!r.stdout.contains("FAIL"), "{}", r.stdout);
}

#[test]
fn a_system_that_never_prompts_fails_once_and_stops() {
    let r = runner_with(
        "stuck",
        "selftest/scenarios",
        &["--time-scale", "0.02", "pass", "wrong", "hang"],
    );
    assert_eq!(r.status, 1);
    has(
        &r.stdout,
        "FAIL pass: the shell's first prompt (\"% \") did not appear within 1.2s\n",
    );
    has(&r.stdout, "  | fake: this is not the system\n");
    has(&r.stdout, "so the other 2 were not run.\n");
    has(&r.stdout, "3 scenarios: 0 passed, 1 failed, 2 not run\n");
}

#[test]
fn with_no_names_every_scenario_is_run_in_order() {
    let r = runner(&[]);
    assert_eq!(r.status, 1);
    let results: Vec<&str> = r
        .stdout
        .lines()
        .filter(|l| l.starts_with("PASS") || l.starts_with("FAIL"))
        .map(|l| l.split([' ', ':']).nth(1).unwrap())
        .collect();
    assert_eq!(
        results,
        ["absent", "exit", "garbage", "hang", "pass", "wrong"]
    );
    has(&r.stdout, "\nPASS pass (");
    has(&r.stdout, "6 scenarios: 1 passed, 5 failed\n");
}

#[test]
fn verbose_shows_the_console() {
    let r = runner(&["-v", "pass"]);
    assert_eq!(r.status, 0);
    has(&r.stdout, "---- pass: every kind of step passes ----\n");
    has(&r.stdout, "% echo hello\nhello\n% cat\n");
    has(&r.stdout, "\nPASS pass (");
}

#[test]
fn list_names_the_scenarios_and_runs_nothing() {
    let r = runner(&["--list"]);
    assert_eq!(r.status, 0);
    has(
        &r.stdout,
        "pass     every kind of step passes (KRN-1, USR-1)\n",
    );
    has(&r.stdout, "wrong    the wrong output fails (KRN-1)\n");
    assert_eq!(r.stdout.lines().count(), 6);
}

#[test]
fn a_mistake_in_a_scenario_file_stops_everything() {
    let r = runner_with("", "selftest/broken", &[]);
    assert_eq!(r.status, 2);
    has(&r.stderr, "ERROR: scenario bad: ");
    has(&r.stderr, "bad.txt: line 5: \"expcet:\" is not known.");
    assert_eq!(r.stdout, "");

    let r = runner(&["nosuch"]);
    assert_eq!(r.status, 2);
    has(&r.stderr, "ERROR: scenario nosuch: cannot read ");
}

#[test]
fn a_wrong_option_prints_the_usage() {
    let r = runner(&["--fast"]);
    assert_eq!(r.status, 2);
    has(&r.stderr, "--fast is not an option\n\nusage: runner");
    let r = runner(&["--time-scale", "quick"]);
    assert_eq!(r.status, 2);
    has(
        &r.stderr,
        "the time scale \"quick\" is not a number above 0",
    );
}

#[test]
fn the_command_and_the_scale_can_come_from_the_environment() {
    let fake = Path::new(env!("CARGO_BIN_EXE_fake"));
    let out = Command::new(env!("CARGO_BIN_EXE_runner"))
        .current_dir(fake.parent().unwrap())
        .env("TEST_SYSTEM", "./fake")
        .env("TEST_TIME_SCALE", "0.5")
        .arg("--scenarios")
        .arg(Path::new(env!("CARGO_MANIFEST_DIR")).join("selftest/scenarios"))
        .arg("hang")
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(1));
    has(
        &String::from_utf8(out.stdout).unwrap(),
        "expected \"% \" within 0.5s",
    );
}

/// The scenarios for the real system cannot be run here, but they can be
/// read: a mistake in one of them is found by this, without QEMU.
#[test]
fn the_real_scenarios_are_well_formed() {
    let out = Command::new(env!("CARGO_BIN_EXE_runner"))
        .arg("--list")
        .output()
        .unwrap();
    let stderr = String::from_utf8(out.stderr).unwrap();
    assert_eq!(out.status.code(), Some(0), "{stderr}");
    let stdout = String::from_utf8(out.stdout).unwrap();
    has(&stdout, "boot  ");
    has(&stdout, "echo  ");
}
