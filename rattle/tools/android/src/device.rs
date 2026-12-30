// Copyright 2026 Anthropic PBC
// SPDX-License-Identifier: Apache-2.0

//! Commands on an Android device. They go through adb's server, whose protocol is
//! <https://android.googlesource.com/platform/packages/modules/adb/+/refs/heads/main/docs/dev/>,
//! or straight to this machine if it is the device.

use std::io::{Read, Write};
use std::net::{Shutdown, TcpStream};
use std::process::{Command, Stdio};

pub enum Device {
    /// Through adb's server, to the device with this serial number or to the only one.
    Adb(Option<String>),
    /// This tool runs on the device.
    Here,
}

fn text(error: std::io::Error) -> String {
    error.to_string()
}

// ---- adb's server

fn connect() -> Result<TcpStream, String> {
    let port = match std::env::var("ANDROID_ADB_SERVER_PORT") {
        Ok(port) => port.parse().map_err(|_| "ANDROID_ADB_SERVER_PORT isn't a port".to_string())?,
        Err(_) => 5037,
    };
    let address = ("127.0.0.1", port);
    TcpStream::connect(address).or_else(|_| {
        // `adb` is a native program too, and is only needed to start its server.
        let started = Command::new("adb").args(["-P", &port.to_string(), "start-server"]).status();
        if !started.is_ok_and(|it| it.success()) {
            return Err(format!("no adb server listens on port {port}, and `adb start-server` can't start one"));
        }
        TcpStream::connect(address).map_err(text)
    })
}

fn read_exactly<const N: usize>(from: &mut TcpStream) -> Result<[u8; N], String> {
    let mut bytes = [0; N];
    from.read_exact(&mut bytes).map_err(|error| format!("adb's server hung up: {error}"))?;
    Ok(bytes)
}

fn read_text(from: &mut TcpStream) -> Result<String, String> {
    let digits = read_exactly::<4>(from)?;
    let size = std::str::from_utf8(&digits).ok().and_then(|it| usize::from_str_radix(it, 16).ok());
    let mut bytes = vec![0; size.ok_or("adb's server sent a malformed length")?];
    from.read_exact(&mut bytes).map_err(text)?;
    Ok(String::from_utf8_lossy(&bytes).into_owned())
}

fn request(stream: &mut TcpStream, what: &str) -> Result<(), String> {
    write!(stream, "{:04x}{what}", what.len()).map_err(text)?;
    match &read_exactly::<4>(stream)? {
        b"OKAY" => Ok(()),
        b"FAIL" => Err(format!("adb: {}", read_text(stream)?)),
        _ => Err("adb's server sent an unknown answer".into()),
    }
}

/// Opens a service of the device's daemon.
fn open(serial: &Option<String>, service: &str) -> Result<TcpStream, String> {
    let mut stream = connect()?;
    let transport = match serial {
        Some(serial) => format!("host:transport:{serial}"),
        None => "host:transport-any".into(),
    };
    request(&mut stream, &transport)?;
    request(&mut stream, service)?;
    Ok(stream)
}

/// Each line has a device's serial number and its state.
pub fn list() -> Result<String, String> {
    let mut stream = connect()?;
    request(&mut stream, "host:devices")?;
    read_text(&mut stream)
}

impl Device {
    /// Runs a command that reads `input`, and gives all that it writes. The caller quotes what it has to.
    pub fn output(&self, command: &str, input: &[u8]) -> Result<String, String> {
        let mut out = Vec::new();
        match self {
            Device::Adb(serial) => {
                let mut stream = open(serial, &format!("exec:{command} 2>&1"))?;
                // A command that fails early stops reading, but still says why.
                let sent = stream.write_all(input);
                let read = stream.read_to_end(&mut out);
                if out.is_empty() {
                    sent.and(read.map(|_| ())).map_err(text)?;
                }
            }
            Device::Here => {
                let mut child = Command::new("/system/bin/sh")
                    .args(["-c", &format!("{command} 2>&1")])
                    .stdin(Stdio::piped())
                    .stdout(Stdio::piped())
                    .spawn()
                    .map_err(|error| format!("/system/bin/sh: {error}. Is this an Android device?"))?;
                let sent = child.stdin.take().expect("it is piped").write_all(input);
                child.stdout.take().expect("it is piped").read_to_end(&mut out).map_err(text)?;
                child.wait().map_err(text)?;
                if out.is_empty() {
                    sent.map_err(text)?;
                }
            }
        }
        Ok(String::from_utf8_lossy(&out).trim().to_string())
    }

    /// Installs an app, or updates it. Android's package manager reads the file as it is sent.
    pub fn install(&self, apk: &[u8], options: &str) -> Result<(), String> {
        let command = format!("cmd package install -r {options} -S {}", apk.len());
        let answer = self.output(&command, apk)?;
        if answer.lines().any(|line| line.starts_with("Success")) {
            Ok(())
        } else if answer.is_empty() {
            Err("Android's package manager gave no answer".into())
        } else {
            Err(answer)
        }
    }

    /// The kinds of machine code that the device runs, the best first.
    pub fn abis(&self) -> Result<Vec<String>, String> {
        let answer = self.output("getprop ro.product.cpu.abilist", &[])?;
        Ok(answer.split(',').map(|it| it.trim().to_string()).filter(|it| !it.is_empty()).collect())
    }

    /// Puts a file on the device, as one that can be run.
    fn push(&self, bytes: &[u8], to: &str) -> Result<(), String> {
        let Device::Adb(serial) = self else {
            return Err("a program that is on the device already can be run without this tool".into());
        };
        let mut stream = open(serial, "sync:")?;
        let mut send = |id: &[u8; 4], n: u32, body: &[u8]| {
            stream.write_all(&[id, &n.to_le_bytes()[..], body].concat()).map_err(text)
        };
        let target = format!("{to},{}", 0o100755);
        send(b"SEND", target.len() as u32, target.as_bytes())?;
        for chunk in bytes.chunks(64 * 1024) {
            send(b"DATA", chunk.len() as u32, chunk)?;
        }
        send(b"DONE", 0, &[])?;
        let status = read_exactly::<4>(&mut stream)?;
        let mut message = vec![0; u32::from_le_bytes(read_exactly(&mut stream)?).min(4096) as usize];
        stream.read_exact(&mut message).map_err(text)?;
        if &status == b"OKAY" { Ok(()) } else { Err(format!("{to}: {}", String::from_utf8_lossy(&message))) }
    }

    /// Runs a program with this one's input and output, or in the runtime of glue/src/screen.rt if that is given.
    /// Gives its exit status.
    pub fn run(&self, program: &[u8], runtime: Option<&[u8]>, arguments: &[String]) -> Result<u8, String> {
        let Device::Adb(serial) = self else {
            return Err("a program that is on the device already can be run without this tool".into());
        };
        let path = format!("/data/local/tmp/rattle-{}", std::process::id());
        let screen = format!("{path}-screen");
        self.push(program, &path)?;
        if let Some(bytes) = runtime {
            self.push(bytes, &screen)?;
        }
        let words: String = arguments.iter().map(|it| format!(" {}", quoted(it))).collect();
        let start = if runtime.is_some() { format!("{screen} {path}") } else { format!("{path}{words}") };
        let result = run_there(serial, &format!("trap 'rm -f {path} {screen}' EXIT; trap 'exit 129' HUP; {start}"));
        if result.is_err() {
            let _ = self.output(&format!("rm -f {path} {screen}"), &[]);
        }
        result
    }
}

/// The word as the device's shell reads it back.
fn quoted(word: &str) -> String {
    format!("'{}'", word.replace('\'', r"'\''"))
}

/// Each packet of this service has a kind, a size and its bytes.
fn run_there(serial: &Option<String>, command: &str) -> Result<u8, String> {
    const INPUT: u8 = 0;
    const OUTPUT: u8 = 1;
    const ERRORS: u8 = 2;
    const EXIT: u8 = 3;
    const CLOSE_INPUT: u8 = 4;

    let mut stream = open(serial, &format!("shell,v2,raw:{command}"))?;
    let mut to = stream.try_clone().map_err(text)?;
    // It ends with this process, if the program doesn't read all of its input.
    std::thread::spawn(move || {
        let mut bytes = [0; 4096];
        let mut send = |kind: u8, body: &[u8]| {
            to.write_all(&[&[kind], &(body.len() as u32).to_le_bytes()[..], body].concat())
        };
        while let Ok(count @ 1..) = std::io::stdin().read(&mut bytes) {
            if send(INPUT, &bytes[..count]).is_err() {
                return;
            }
        }
        let _ = send(CLOSE_INPUT, &[]);
    });
    loop {
        let [kind] = read_exactly::<1>(&mut stream)?;
        let mut body = vec![0; u32::from_le_bytes(read_exactly(&mut stream)?) as usize];
        stream.read_exact(&mut body).map_err(text)?;
        match kind {
            OUTPUT => std::io::stdout().write_all(&body).and_then(|_| std::io::stdout().flush()).map_err(text)?,
            ERRORS => std::io::stderr().write_all(&body).map_err(text)?,
            EXIT => {
                let _ = stream.shutdown(Shutdown::Both);
                return Ok(body.first().copied().unwrap_or(1));
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::quoted;

    #[test]
    fn quotes_words() {
        assert_eq!(quoted("a b"), "'a b'");
        assert_eq!(quoted("it's $(x)"), r"'it'\''s $(x)'");
    }
}
