// Copyright 2026 Anthropic PBC
// SPDX-License-Identifier: Apache-2.0

//! Packs a native program into an Android app, and installs apps, without Java. See README.md.

mod device;
mod manifest;
mod sign;
mod zip;

use device::Device;
use manifest::{is_app_id, Manifest};
use std::path::{Path, PathBuf};
use std::process::ExitCode;

const USAGE: &str = "\
rattle-android package --id ORG.EXAMPLE.APP [OPTION..] --output APP.apk PROGRAM
    --name NAME             what the launcher shows, by default the id's last word
    --version-code N        has to rise with each update, by default 1
    --version-name TEXT     by default 1.0
    --permission NAME       such as android.permission.INTERNET, and can be repeated
    --file NAME=FILE        puts a file beside the program, as libNAME.so, and can be repeated
    --root                  runs the program without Java, on a rooted phone
    --debuggable            lets debuggers attach
    --glue FOLDER           what glue/build.sh wrote, by default the folder `glue` beside this tool
    --key FILE              by default ~/.android/rattle.key, which is made if it is missing
rattle-android install [DEVICE] [--launch ID] APP.apk
rattle-android uninstall [DEVICE] ID
rattle-android launch [DEVICE] ID
rattle-android run [DEVICE] [--screen] PROGRAM [ARGUMENT..]
rattle-android devices

    --screen                shows the program on the device's screen, without Java
    --glue FOLDER           as above

DEVICE is `--serial NUMBER` if adb knows several, or `--here` on the device itself.";

const ARM64: &str = "arm64-v8a";
const X86_64: &str = "x86_64";

/// Takes options off the front and the back of a command line.
struct Arguments {
    rest: Vec<String>,
}

impl Arguments {
    fn flag(&mut self, name: &str) -> bool {
        let found = self.rest.iter().position(|it| it == name);
        found.map(|index| self.rest.remove(index)).is_some()
    }

    fn option(&mut self, name: &str) -> Result<Option<String>, String> {
        let Some(index) = self.rest.iter().position(|it| it == name) else { return Ok(None) };
        if index + 1 >= self.rest.len() {
            return Err(format!("{name} needs a value"));
        }
        self.rest.remove(index);
        Ok(Some(self.rest.remove(index)))
    }

    /// The folder of what glue/build.sh wrote.
    fn glue(&mut self) -> Result<PathBuf, String> {
        match self.option("--glue")? {
            Some(path) => Ok(path.into()),
            None => Ok(std::env::current_exe().map_err(|error| error.to_string())?.with_file_name("glue")),
        }
    }

    fn device(&mut self) -> Result<Device, String> {
        if self.flag("--here") {
            return Ok(Device::Here);
        }
        Ok(Device::Adb(self.option("--serial")?))
    }

    /// The one word that is left.
    fn only(self, what: &str) -> Result<String, String> {
        match <[String; 1]>::try_from(self.rest) {
            Ok([word]) if !word.starts_with("--") => Ok(word),
            Ok([word]) => Err(format!("unknown option {word}")),
            Err(words) => Err(format!("expected {what}, and got {} words", words.len())),
        }
    }

    fn app_id(self) -> Result<String, String> {
        checked_id(self.only("an app's id")?)
    }
}

/// An id goes into the device's shell, so this also keeps other text out of there.
fn checked_id(id: String) -> Result<String, String> {
    if is_app_id(&id) { Ok(id) } else { Err(format!("{id:?} isn't an app's id, such as org.example.app")) }
}

fn read(path: impl AsRef<Path>) -> Result<Vec<u8>, String> {
    std::fs::read(&path).map_err(|error| format!("{}: {error}", path.as_ref().display()))
}

/// Android's name for the kind of machine code in an ELF file.
fn abi_of(path: &str, bytes: &[u8]) -> Result<&'static str, String> {
    let machine = bytes.get(18..20).filter(|_| bytes.starts_with(b"\x7fELF\x02\x01"));
    match machine.map(|it| u16::from_le_bytes([it[0], it[1]])) {
        Some(183) => Ok(ARM64),
        Some(62) => Ok(X86_64),
        _ => Err(format!("{path} isn't an ELF file for 64-bit ARM or x86-64")),
    }
}

fn package(mut arguments: Arguments) -> Result<(), String> {
    let id = checked_id(arguments.option("--id")?.ok_or("--id is missing")?)?;
    let output = arguments.option("--output")?.ok_or("--output is missing")?;
    let label = arguments.option("--name")?;
    let version_code = match arguments.option("--version-code")? {
        Some(text) => text.parse().map_err(|_| "--version-code has to be a number".to_string())?,
        None => 1,
    };
    let version_name = arguments.option("--version-name")?.unwrap_or("1.0".into());
    let is_debuggable = arguments.flag("--debuggable");
    let is_root = arguments.flag("--root");
    let glue = arguments.glue()?;
    let key = match arguments.option("--key")? {
        Some(path) => PathBuf::from(path),
        None => PathBuf::from(std::env::var("HOME").map_err(|_| "HOME isn't set, so --key is needed")?)
            .join(".android/rattle.key"),
    };
    let mut permissions = Vec::new();
    while let Some(permission) = arguments.option("--permission")? {
        permissions.push(permission);
    }
    let mut files: Vec<(String, String)> = Vec::new();
    while let Some(word) = arguments.option("--file")? {
        let (name, path) = word.split_once('=').ok_or("--file needs NAME=FILE")?;
        let is_plain = !name.is_empty() && name.bytes().all(|it| it.is_ascii_alphanumeric() || it == b'_' || it == b'-');
        if !is_plain || ["main", "program", "screen"].contains(&name) || files.iter().any(|it| it.0 == name) {
            return Err(format!("{name:?} can't name a file: it is taken, or has more than letters, digits, - and _"));
        }
        files.push((name.into(), path.into()));
    }
    let program = arguments.only("a program")?;

    let program_bytes = read(&program)?;
    let abi = abi_of(&program, &program_bytes)?;
    let glue_bytes = read(glue.join(abi).join("libmain.so"))?;
    let label = label.unwrap_or_else(|| id.rsplit('.').next().unwrap_or(&id).into());
    for text in [&label, &version_name].into_iter().chain(&permissions) {
        if text.is_empty() || text.len() > 1000 {
            return Err("a name is empty, or longer than 1000 bytes".into());
        }
    }
    let manifest = Manifest { id, label, version_code, version_name, is_debuggable, permissions };

    // Android unpacks only files that are named like libraries, so the program is named like one.
    let entry = |name: &str, bytes| zip::Entry { name: name.into(), bytes };
    let mut entries = vec![
        entry("AndroidManifest.xml", manifest.encode()),
        entry(&format!("lib/{abi}/libmain.so"), glue_bytes),
        entry(&format!("lib/{abi}/libprogram.so"), program_bytes),
    ];
    if is_root {
        entries.push(entry(&format!("lib/{abi}/libscreen.so"), read(glue.join(abi).join("libscreen.so"))?));
    }
    for (name, path) in files {
        entries.push(entry(&format!("lib/{abi}/lib{name}.so"), read(path)?));
    }
    let parts = zip::write(&entries);
    let signed = sign::sign(parts, &sign::key_from(&key)?);
    std::fs::write(&output, &signed).map_err(|error| format!("{output}: {error}"))?;
    println!("{output}: {}, {} KiB", manifest.id, signed.len().div_ceil(1024));
    Ok(())
}

/// Fails if the device can't run the app's native code, which Android's own message says less clearly.
fn check_abis(device: &Device, names: &[String]) -> Result<(), String> {
    let mut needed: Vec<&str> = names.iter().filter_map(|it| it.strip_prefix("lib/")?.split('/').next()).collect();
    needed.sort();
    needed.dedup();
    let known = device.abis()?;
    if needed.is_empty() || known.is_empty() || needed.iter().any(|it| known.iter().any(|own| own == it)) {
        return Ok(());
    }
    Err(format!("the app is for {}, and the device runs {}", needed.join(", "), known.join(", ")))
}

fn install(mut arguments: Arguments) -> Result<(), String> {
    let device = arguments.device()?;
    let id = arguments.option("--launch")?.map(checked_id).transpose()?;
    let path = arguments.only("an APK")?;
    let apk = read(&path)?;
    let names = zip::names(&apk).ok_or_else(|| format!("{path} isn't a zip file, so it is no APK"))?;
    if !names.iter().any(|it| it == "AndroidManifest.xml") {
        return Err(format!("{path} has no AndroidManifest.xml, so it is no APK"));
    }
    check_abis(&device, &names)?;
    device.install(&apk, "")?;
    let has_java = names.iter().any(|it| it.ends_with(".dex"));
    println!("installed {path}, which has {}", if has_java { "Java code too" } else { "only native code" });
    id.map_or(Ok(()), |id| launch(&device, &id))
}

fn uninstall(mut arguments: Arguments) -> Result<(), String> {
    let device = arguments.device()?;
    let id = arguments.app_id()?;
    match device.output(&format!("cmd package uninstall {id}"), &[])? {
        answer if answer.starts_with("Success") => Ok(println!("uninstalled {id}")),
        answer => Err(answer),
    }
}

fn launch(device: &Device, id: &str) -> Result<(), String> {
    // With only an id, this looks for what a launcher would start.
    let found = device.output(&format!("cmd package resolve-activity --brief {id}"), &[])?;
    let activity = found.lines().last().filter(|it| it.starts_with(&format!("{id}/")));
    let activity = activity.ok_or_else(|| format!("{id} isn't installed, or has nothing to launch"))?;
    let answer = device.output(&format!("am start -W -n '{}'", activity.replace('\'', "")), &[])?;
    if answer.contains("Error") { Err(answer) } else { Ok(println!("launched {id}")) }
}

fn run() -> Result<ExitCode, String> {
    let mut words = std::env::args().skip(1);
    let command = words.next().unwrap_or_default();
    let mut arguments = Arguments { rest: words.collect() };
    match command.as_str() {
        "package" => package(arguments)?,
        "install" => install(arguments)?,
        "uninstall" => uninstall(arguments)?,
        "launch" => {
            let device = arguments.device()?;
            launch(&device, &arguments.app_id()?)?;
        }
        "run" => {
            // What follows the program is its own.
            let mut own = Arguments { rest: Vec::new() };
            while let Some("--serial" | "--here" | "--screen" | "--glue") = arguments.rest.first().map(String::as_str) {
                let has_value = matches!(arguments.rest[0].as_str(), "--serial" | "--glue");
                own.rest.extend(arguments.rest.drain(..(1 + usize::from(has_value)).min(arguments.rest.len())));
            }
            let device = own.device()?;
            let is_on_screen = own.flag("--screen");
            let glue = own.glue()?;
            if arguments.rest.is_empty() {
                return Err("expected a program".into());
            }
            let program = arguments.rest.remove(0);
            let bytes = read(&program)?;
            let abi = abi_of(&program, &bytes)?;
            if is_on_screen && !arguments.rest.is_empty() {
                return Err("a program on the screen takes no arguments".into());
            }
            let runtime = is_on_screen.then(|| read(glue.join(abi).join("libscreen.so"))).transpose()?;
            return device.run(&bytes, runtime.as_deref(), &arguments.rest).map(ExitCode::from);
        }
        "devices" => print!("{}", device::list()?),
        "--help" | "help" => println!("{USAGE}"),
        _ => return Err(format!("unknown command {command:?}\n\n{USAGE}")),
    }
    Ok(ExitCode::SUCCESS)
}

fn main() -> ExitCode {
    run().unwrap_or_else(|error| {
        eprintln!("error: {error}");
        ExitCode::FAILURE
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tells_abis_apart() {
        let header = |machine: u8| [&b"\x7fELF\x02\x01"[..], &[0; 12], &[machine, 0]].concat();
        assert_eq!(abi_of("a", &header(183)), Ok(ARM64));
        assert_eq!(abi_of("a", &header(62)), Ok(X86_64));
        assert!(abi_of("a", &header(40)).is_err());
        assert!(abi_of("a", b"#!/bin/sh").is_err());
    }

    #[test]
    fn takes_options() {
        let mut it = Arguments { rest: ["--serial", "x", "a.apk"].map(String::from).to_vec() };
        assert!(matches!(it.device(), Ok(Device::Adb(Some(serial))) if serial == "x"));
        assert_eq!(it.only("an APK"), Ok("a.apk".into()));
        assert!(Arguments { rest: vec!["--key".into()] }.option("--key").is_err());
        assert!(checked_id("a.b;reboot".into()).is_err());
    }
}
