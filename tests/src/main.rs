//! runner: test the whole system from outside, at its console.
//!
//! For each scenario (a text file in tests/scenarios) the runner starts the
//! system in QEMU, waits for the shell's prompt, types what the scenario
//! says to type, and checks that what comes back is what the scenario
//! expects. Then it ends QEMU: every scenario has a newly started system to
//! itself. tests/README.md describes the scenarios and how to run them.
//!
//! No V6 original. V6 was tested by its authors using it.
//!
//! The parts:
//!   scenario.rs   reading a scenario file
//!   console.rs    what the system has printed, and finding text in it
//!   run.rs        following a scenario, a step at a time
//!   system.rs     the system as a child process
//!   bin/fake.rs   a stand-in for the system, for testing the runner

mod console;
mod run;
mod scenario;
mod system;

use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::Instant;

use console::{Console, visible};
use run::{End, Run};
use scenario::Scenario;
use system::System;

/// The directory this package is in: tests, at the top of the repository.
const HERE: &str = env!("CARGO_MANIFEST_DIR");
/// The program the default command runs.
const QEMU: &str = "qemu-system-aarch64";
/// The most lines of the system's output shown for one failure.
const SHOWN: usize = 40;

/// Exit status: the tests could not be run at all. (A failed scenario is
/// status 1.)
const CANNOT: u8 = 2;

const USAGE: &str = "\
usage: runner [options] [scenario ...]

Runs scenarios against the system, started in QEMU: a new system for each.
A scenario is named by its file in tests/scenarios, without the \".txt\".
With no names, every scenario is run.

  --list            list the scenarios, and run nothing
  -v, --verbose     show the system's console as the scenarios run
  --time-scale N    multiply every time limit by N (for a slow machine);
                    or set TEST_TIME_SCALE
  --system \"CMD\"    the command that starts the system, in place of QEMU,
                    split at its spaces; or set TEST_SYSTEM
  --scenarios DIR   where the scenario files are, in place of tests/scenarios
  -h, --help        print this

Exit status: 0 if every scenario passed, 1 if one failed, 2 if the tests
could not be run (the system would not start, or a scenario file is wrong).
See tests/README.md.";

/// The kernel image `make` builds.
fn image() -> PathBuf {
    Path::new(HERE).join("../kernel/kernel8.img")
}

/// The command that starts the system when none is given: the one `make
/// run` uses (the Makefile's run target), and two options more.
///
/// `-serial stdio` joins the Pi's serial port to QEMU's standard input and
/// output, which here are our pipes. `-monitor none`: QEMU has a command
/// prompt of its own, the monitor, and it must not be given our pipes or
/// wait for a terminal. `-no-reboot`: if the system resets the machine,
/// QEMU exits and we report it, where otherwise it would start again and
/// the scenario would carry on against a system in an unknown state.
fn qemu() -> Vec<String> {
    let image = image();
    let image = image.to_string_lossy();
    [
        QEMU,
        "-M",
        "raspi3b",
        "-kernel",
        &image,
        "-display",
        "none",
        "-serial",
        "stdio",
        "-monitor",
        "none",
        "-no-reboot",
    ]
    .map(str::to_string)
    .to_vec()
}

/// What the command line and the environment asked for.
struct Options {
    names: Vec<String>,
    list: bool,
    verbose: bool,
    scale: f64,
    /// The command that starts the system, if it is not the default.
    system: Option<Vec<String>>,
    dir: PathBuf,
}

fn options() -> Result<Options, String> {
    let mut o = Options {
        names: Vec::new(),
        list: false,
        verbose: false,
        scale: 1.0,
        system: None,
        dir: Path::new(HERE).join("scenarios"),
    };
    // The environment first, so that the command line can overrule it.
    let mut scale = std::env::var("TEST_TIME_SCALE").ok();
    let mut system = std::env::var("TEST_SYSTEM").ok();
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        let mut value = || {
            args.next()
                .ok_or(format!("{arg} needs a value after it\n\n{USAGE}"))
        };
        match arg.as_str() {
            "--list" => o.list = true,
            "-v" | "--verbose" => o.verbose = true,
            "--time-scale" => scale = Some(value()?),
            "--system" => system = Some(value()?),
            "--scenarios" => o.dir = PathBuf::from(value()?),
            "-h" | "--help" => return Err(USAGE.to_string()),
            _ if arg.starts_with('-') => {
                return Err(format!("{arg} is not an option\n\n{USAGE}"));
            }
            _ => o.names.push(arg),
        }
    }
    if let Some(s) = scale {
        match s.parse::<f64>() {
            Ok(n) if n > 0.0 && n.is_finite() => o.scale = n,
            _ => return Err(format!("the time scale \"{s}\" is not a number above 0")),
        }
    }
    if let Some(s) = system {
        let argv: Vec<String> = s.split_whitespace().map(str::to_string).collect();
        if argv.is_empty() {
            return Err("the command to start the system is empty".to_string());
        }
        o.system = Some(argv);
    }
    Ok(o)
}

/// The names of all the scenarios in the directory, in alphabetical order.
fn all(dir: &Path) -> Result<Vec<String>, String> {
    let entries =
        std::fs::read_dir(dir).map_err(|e| format!("cannot read {}: {e}", dir.display()))?;
    let mut names: Vec<String> = entries
        .filter_map(|e| e.ok())
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|x| x == "txt"))
        .filter_map(|p| Some(p.file_stem()?.to_str()?.to_string()))
        .collect();
    names.sort();
    if names.is_empty() {
        return Err(format!("there are no scenarios in {}", dir.display()));
    }
    Ok(names)
}

/// Read and check the scenario files. All of them, before any is run: a
/// mistake in the last one should not be found after ten minutes of the
/// others.
fn load(dir: &Path, names: &[String]) -> Result<Vec<Scenario>, String> {
    let mut scenarios = Vec::new();
    for name in names {
        let path = dir.join(format!("{name}.txt"));
        let text = std::fs::read_to_string(&path)
            .map_err(|e| format!("scenario {name}: cannot read {}: {e}", path.display()))?;
        let s = scenario::parse(name, &text)
            .map_err(|why| format!("scenario {name}: {}: {why}", path.display()))?;
        scenarios.push(s);
    }
    Ok(scenarios)
}

/// Print some of the system's output, a line to a line, with the control
/// characters made visible: the last SHOWN lines of it.
fn show(heading: &str, bytes: &[u8]) {
    println!("  {heading}");
    let lines = visible(bytes);
    if lines.is_empty() {
        println!("  | (nothing)");
    }
    let skip = lines.len().saturating_sub(SHOWN);
    if skip > 0 {
        println!("  | ... ({skip} lines before these are not shown: --verbose shows everything)");
    }
    for line in &lines[skip..] {
        println!("  | {line}");
    }
}

/// After a failure: what the system printed, in two parts, divided where
/// the scenario had read to. The mistake is nearly always in the second.
fn transcript(console: &Console, sys: &System) {
    let (before, after) = console.out.split_at(console.pos);
    if before.is_empty() {
        show("What the system printed:", after);
    } else {
        show(
            "What the system printed, as far as the scenario had read:",
            before,
        );
        show(
            "What it printed after that, where the scenario was looking:",
            after,
        );
    }
    if !sys.stderr.is_empty() {
        show(
            "What the command that runs the system wrote as errors:",
            &sys.stderr,
        );
    }
}

fn main() -> ExitCode {
    let o = match options() {
        Ok(o) => o,
        Err(why) => {
            eprintln!("{why}");
            return ExitCode::from(CANNOT);
        }
    };
    let names = if o.names.is_empty() {
        all(&o.dir)
    } else {
        Ok(o.names.clone())
    };
    let scenarios = match names.and_then(|names| load(&o.dir, &names)) {
        Ok(s) => s,
        Err(why) => {
            eprintln!("ERROR: {why}");
            return ExitCode::from(CANNOT);
        }
    };

    if o.list {
        let width = scenarios.iter().map(|s| s.name.len()).max().unwrap_or(0);
        for s in &scenarios {
            println!("{:width$}  {} ({})", s.name, s.title, s.verifies.join(", "));
        }
        return ExitCode::SUCCESS;
    }

    let default = o.system.is_none();
    if default && !image().exists() {
        eprintln!(
            "ERROR: there is no kernel/kernel8.img to run. Build it with \"make\", or run the \
             tests with \"make test-qemu\", which builds it first."
        );
        return ExitCode::from(CANNOT);
    }
    let argv = o.system.clone().unwrap_or_else(qemu);

    let (mut passed, mut failed) = (0, 0);
    for (i, s) in scenarios.iter().enumerate() {
        if o.verbose {
            println!("---- {}: {} ----", s.name, s.title);
        }
        let started = Instant::now();
        let mut sys = match System::start(&argv) {
            Ok(sys) => sys,
            Err(e) => {
                eprintln!("ERROR: cannot start the system: \"{}\": {e}", argv[0]);
                if e.kind() == std::io::ErrorKind::NotFound && default {
                    eprintln!(
                        "{QEMU} was not found. These tests run the system in QEMU, which must \
                         be installed and on the PATH: see docs/build.md."
                    );
                }
                eprintln!("The tests could not be run. This is not a test failure.");
                return ExitCode::from(CANNOT);
            }
        };
        let mut run = Run {
            sys: &mut sys,
            console: Console::default(),
            scale: o.scale,
            live: o.verbose,
        };
        let end = run.scenario(s);
        let console = run.console;
        // The live console may have stopped in the middle of a line.
        if o.verbose && console.out.last().is_some_and(|&c| c != b'\n') {
            println!();
        }
        match end {
            End::Pass => {
                passed += 1;
                println!("PASS {} ({:.1}s)", s.name, started.elapsed().as_secs_f64());
            }
            End::Fail(why) => {
                failed += 1;
                println!("FAIL {}: {why}", s.name);
                transcript(&console, &sys);
            }
            End::NoBoot(why) => {
                failed += 1;
                println!("FAIL {}: {why}", s.name);
                transcript(&console, &sys);
                let left = scenarios.len() - i - 1;
                if left > 0 {
                    println!(
                        "Every scenario starts the same way, so the other {left} were not run."
                    );
                }
                break;
            }
            End::NotRunning(why) => {
                // Not a failure of the scenario: there was nothing to test.
                println!("ERROR: {why}");
                transcript(&console, &sys);
                println!(
                    "The command was: {}\nThe system did not start, so the tests could not be \
                     run. This is not a test failure.",
                    argv.join(" ")
                );
                return ExitCode::from(CANNOT);
            }
        }
    }

    let total = scenarios.len();
    let not_run = total - passed - failed;
    let mut summary = format!(
        "{total} scenario{}: {passed} passed, {failed} failed",
        if total == 1 { "" } else { "s" }
    );
    if not_run > 0 {
        summary.push_str(&format!(", {not_run} not run"));
    }
    println!("{summary}");
    if failed == 0 && not_run == 0 {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    }
}
