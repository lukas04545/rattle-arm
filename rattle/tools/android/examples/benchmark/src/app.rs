// Copyright 2026 Anthropic PBC
// SPDX-License-Identifier: Apache-2.0

//! The app's program: runs the tests in each language, one at a time, and shows their times side by side.

use std::io::{Read, Result, Write};
use std::path::Path;
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};
use std::time::{Duration, Instant};

/// The first is what the others are compared with.
const LANGUAGES: [&str; 3] = ["Rust", "Java", "Rattle"];

/// In the order of their numbers in main.rt
const TESTS: [&str; 6] = ["Calls", "Byte array", "Sorting", "Matrix", "Fractal", "Checksum"];

/// How long a test runs in each turn before it counts
const WARM_UP: Duration = Duration::from_millis(500);

/// How long a batch of passes takes at least, and how many batches there are. The fastest counts.
const LONG_ENOUGH: Duration = Duration::from_millis(40);
const BATCHES: usize = 8;

/// A phone may run one of them on a slower core, so each gets more than one turn, and the best time counts. Android also
/// compiles Java's code in the background, and may only be done with it by the second turn.
const ROUNDS: usize = 2;

/// For each test the nanoseconds and the result.
type Times = Vec<(f64, u64)>;

/// To the screen, and to Android's log.
fn show(line: &str) {
    println!("{line}");
    eprintln!("{line}");
}

fn property(name: &str) -> String {
    let output = Command::new("/system/bin/getprop").arg(name).stdin(Stdio::null()).output();
    output.map(|it| String::from_utf8_lossy(&it.stdout).trim().to_string()).unwrap_or_default()
}

/// A process that has the tests in one language, and waits for requests.
struct Runner {
    process: Child,
    input: ChildStdin,
    output: ChildStdout,
}

impl Runner {
    fn start(folder: &Path, language: &str) -> Result<Runner> {
        // `package --file` named them.
        let file = folder.join(format!("lib{}.so", language.to_lowercase()));
        let mut command = if language == "Java" {
            // Android's own runtime, which compiles the code while it runs, as it does for an app.
            let mut runtime = Command::new("/system/bin/app_process64");
            runtime.arg(format!("-Djava.class.path={}", file.display())).args(["/system/bin", "Bench"]);
            runtime
        } else {
            Command::new(&file)
        };
        let mut process = command.stdin(Stdio::piped()).stdout(Stdio::piped()).spawn()?;
        let input = process.stdin.take().expect("it is piped");
        let output = process.stdout.take().expect("it is piped");
        Ok(Runner { process, input, output })
    }

    /// Runs a test that often, and gives the time and the result.
    fn ask(&mut self, test: usize, passes: u32) -> Result<(Duration, u64)> {
        let mut request = vec![test as u8];
        request.extend(passes.to_le_bytes());
        let mut answer = [0; 8];
        let start = Instant::now();
        self.input.write_all(&request)?;
        self.output.read_exact(&mut answer)?;
        Ok((start.elapsed(), u64::from_le_bytes(answer)))
    }

    /// Gives the nanoseconds of one pass, and the result.
    fn measure(&mut self, test: usize) -> Result<(f64, u64)> {
        let start = Instant::now();
        while start.elapsed() < WARM_UP {
            self.ask(test, 1)?;
        }
        // With enough passes the pipes take no time worth mentioning.
        let mut passes = 1;
        while self.ask(test, passes)?.0 < LONG_ENOUGH && passes < 1 << 30 {
            passes *= 2;
        }
        let (mut best, mut result) = self.ask(test, passes)?;
        for _ in 1..BATCHES {
            let (time, same) = self.ask(test, passes)?;
            best = best.min(time);
            result = same;
        }
        Ok((best.as_nanos() as f64 / passes as f64, result))
    }
}

impl Drop for Runner {
    fn drop(&mut self) {
        let _ = self.process.kill();
        let _ = self.process.wait();
    }
}

fn microseconds(nanoseconds: f64) -> String {
    let time = nanoseconds / 1000.0;
    if time < 100.0 { format!("{time:.1}") } else { format!("{time:.0}") }
}

/// `value` takes a language's and a test's number.
fn table(title: &str, value: impl Fn(usize, usize) -> String) {
    show("");
    show(title);
    show(&format!("{:<11}{}", "", LANGUAGES.map(|it| format!("{it:>10}")).concat()));
    for (test, label) in TESTS.iter().enumerate() {
        let values: String = (0..LANGUAGES.len()).map(|language| format!("{:>10}", value(language, test))).collect();
        show(&format!("{label:<11}{values}"));
    }
}

fn compare() -> std::result::Result<(), String> {
    let program = std::env::current_exe().map_err(|error| error.to_string())?;
    let folder = program.parent().ok_or("the program has no folder")?;
    show("Rattle benchmark");
    show(&format!("{}, Android {}", property("ro.product.model"), property("ro.build.version.release")));
    show("Takes about 40 seconds..");

    let mut runners = Vec::new();
    for language in LANGUAGES {
        runners.push(Runner::start(folder, language).map_err(|error| format!("{language} doesn't start: {error}"))?);
    }
    let mut best: Vec<Times> = vec![Vec::new(); LANGUAGES.len()];
    for round in 1..=ROUNDS {
        for ((own, language), runner) in best.iter_mut().zip(LANGUAGES).zip(&mut runners) {
            println!("  round {round} of {ROUNDS}: {language}");
            let times: Result<Times> = (0..TESTS.len()).map(|test| runner.measure(test)).collect();
            let times = times.map_err(|error| format!("{language} failed: {error}"))?;
            if own.is_empty() {
                own.clone_from(&times);
            }
            for (old, new) in own.iter_mut().zip(times) {
                old.0 = old.0.min(new.0);
            }
        }
    }
    for (test, label) in TESTS.iter().enumerate() {
        if best.iter().any(|it| it[test].1 != best[0][test].1) {
            return Err(format!("{label}: the languages have different results, so the times mean nothing"));
        }
    }

    let ratio = |language: usize, test: usize| best[language][test].0 / best[0][test].0;
    table("Microseconds (less is better)", |language, test| microseconds(best[language][test].0));
    table("Times as long as Rust", |language, test| format!("{:.1}x", ratio(language, test)));
    // The mean for ratios is the geometric one.
    let mean = |language: usize| {
        let sum: f64 = (0..TESTS.len()).map(|test| ratio(language, test).ln()).sum();
        format!("{:>9.1}x", (sum / TESTS.len() as f64).exp())
    };
    show(&format!("{:<11}{}", "On average", (0..LANGUAGES.len()).map(mean).collect::<String>()));
    show("");
    show("All results agree.");
    Ok(())
}

fn main() {
    if let Err(problem) = compare() {
        show(&problem);
        std::process::exit(1);
    }
}
