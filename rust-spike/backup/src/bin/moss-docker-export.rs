//! Linux Docker-host exporter. Recovery words go to the controlling terminal once, never JSON.
use serde_json::{json, Value};
use std::fs::OpenOptions;
use std::io::Write;
use std::path::Path;
use std::process::ExitCode;

/// `inventory --config plan.json`: read-only, needs no terminal, output file or confirmation flag.
fn inventory(args: &[String]) -> Result<Value, String> {
    if args.len() != 2 || args[0] != "--config" {
        return Err("usage: moss-docker-export inventory --config plan.json".into());
    }
    let data = std::fs::read(&args[1]).map_err(|_| "Cannot read the inventory plan")?;
    let plan = serde_json::from_slice(&data).map_err(|_| "Cannot parse the inventory plan")?;
    let report = moss_backup::inventory::inventory(&plan)?;
    if report["unclassified"]
        .as_array()
        .is_some_and(|u| !u.is_empty())
    {
        println!(
            "{}",
            json!({"ok":false,"code":"inventory_unclassified","report":report})
        );
        std::process::exit(2);
    }
    Ok(report)
}

fn run() -> Result<Value, String> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.len() == 2 && args[0] == "check-fence" {
        let receipt = std::fs::read(&args[1]).map_err(|_| "Cannot read the fence receipt")?;
        let receipt =
            serde_json::from_slice(&receipt).map_err(|_| "Cannot parse the fence receipt")?;
        moss_backup::docker::check_fence(&receipt)?;
        return Ok(json!({"fenced":true}));
    }
    if args.len() == 2 && args[0] == "check-one-writer" {
        let receipt = std::fs::read(&args[1]).map_err(|_| "Cannot read the fence receipt")?;
        let receipt: Value =
            serde_json::from_slice(&receipt).map_err(|_| "Cannot parse the fence receipt")?;
        let ids = moss_backup::docker::check_fence(&receipt);
        let report = moss_backup::one_writer::report(&receipt)?;
        if ids.is_err() || report["ok"] != true {
            println!(
                "{}",
                json!({"ok":false,"code":"one_writer_refused","report":report,
                "reason":ids.err().or_else(|| moss_backup::one_writer::check(&receipt).err())})
            );
            std::process::exit(2);
        }
        return Ok(report);
    }
    // `retire-instance --instance F --install I` stops Rust for good (writes the retired mark).
    // `release-fence RECEIPT --instance F` restarts the old app once Rust is retired.
    if args.first().map(String::as_str) == Some("retire-instance") && args.len() == 5 {
        let (mut instance, mut install) = (None, None);
        for pair in args[1..].chunks(2) {
            match pair[0].as_str() {
                "--instance" => instance = Some(pair[1].as_str()),
                "--install" => install = Some(pair[1].as_str()),
                _ => {
                    return Err(
                        "usage: moss-docker-export retire-instance --instance F --install I".into(),
                    )
                }
            }
        }
        return moss_backup::rollback::retire(
            Path::new(instance.ok_or("--instance is required")?),
            Path::new(install.ok_or("--install is required")?),
        );
    }
    // `freeze-instance` and `verify-branch` take the same options as `retire-instance`.
    if matches!(
        args.first().map(String::as_str),
        Some("freeze-instance" | "verify-branch")
    ) && args.len() == 5
    {
        let (mut instance, mut install) = (None, None);
        for pair in args[1..].chunks(2) {
            match pair[0].as_str() {
                "--instance" => instance = Some(pair[1].as_str()),
                "--install" => install = Some(pair[1].as_str()),
                _ => {
                    return Err(format!(
                        "usage: moss-docker-export {} --instance F --install I",
                        args[0]
                    ))
                }
            }
        }
        let instance = Path::new(instance.ok_or("--instance is required")?);
        let install = Path::new(install.ok_or("--install is required")?);
        return if args[0] == "freeze-instance" {
            moss_backup::branch::freeze(instance, install)
        } else {
            moss_backup::branch::verify_branch(instance, install)
        };
    }
    // `reconcile-prepare RECEIPT --instance F --install I` builds the recovery copy.
    // `reconcile-accept RECEIPT --instance F --install I --digest D` marks it and starts the app.
    if matches!(
        args.first().map(String::as_str),
        Some("reconcile-prepare" | "reconcile-accept")
    ) {
        let usage = format!(
            "usage: moss-docker-export {} RECEIPT --instance F --install I{}",
            args[0],
            if args[0] == "reconcile-accept" {
                " --digest D"
            } else {
                ""
            }
        );
        let (mut instance, mut install, mut digest) = (None, None, None);
        for pair in args.get(2..).unwrap_or(&[]).chunks(2) {
            let value = pair.get(1).map(String::as_str);
            match pair[0].as_str() {
                "--instance" => instance = value,
                "--install" => install = value,
                "--digest" => digest = value,
                _ => return Err(usage),
            }
        }
        let receipt = Path::new(args.get(1).ok_or(usage.clone())?);
        let instance = Path::new(instance.ok_or(usage.clone())?);
        let install = Path::new(install.ok_or(usage.clone())?);
        return if args[0] == "reconcile-prepare" {
            moss_backup::reconcile::prepare(receipt, instance, install)
        } else {
            moss_backup::reconcile::accept(receipt, instance, install, digest.ok_or(usage)?)
        };
    }
    // `start-old-app RECEIPT --nothing-imported` starts the old app again after an export that
    // was refused or abandoned before any import.
    if args.first().map(String::as_str) == Some("start-old-app") {
        if args.len() != 3 || args[2] != "--nothing-imported" {
            return Err(
                "usage: moss-docker-export start-old-app receipt.fence.json --nothing-imported"
                    .into(),
            );
        }
        return moss_backup::rollback::start_again(Path::new(&args[1]), true);
    }
    if args.first().map(String::as_str) == Some("release-fence") {
        if args.len() != 4 || args[2] != "--instance" {
            return Err("usage: moss-docker-export release-fence receipt.json --instance F".into());
        }
        return moss_backup::rollback::release(Path::new(&args[1]), Path::new(&args[3]));
    }
    if args.first().map(String::as_str) == Some("inventory") {
        return inventory(&args[1..]);
    }
    let mut config = None;
    let mut output = None;
    let mut recovery_fd = None;
    let mut pairs = args.chunks_exact(2);
    for pair in &mut pairs {
        match pair[0].as_str() {
            "--config" => config = Some(pair[1].as_str()),
            "--output" => output = Some(pair[1].as_str()),
            "--recovery-fd" => {
                recovery_fd = Some(
                    pair[1]
                        .parse::<u32>()
                        .map_err(|_| "Recovery fd must be an inherited private pipe")?,
                )
            }
            _ => return Err("Unknown exporter option".into()),
        }
    }
    if !pairs.remainder().is_empty() {
        return Err("Each exporter option needs a value".into());
    }
    let config = config.ok_or("usage: moss-docker-export --config plan.json --output move.mossbak [--recovery-fd FD] | check-fence receipt.json")?;
    let output = output.ok_or("--output is required")?;
    let data = std::fs::read(config).map_err(|_| "Cannot read the export plan")?;
    let plan = serde_json::from_slice(&data).map_err(|_| "Cannot parse the export plan")?;
    // Open the delivery channel before any source mutation. Automated callers inherit a private
    // pipe; the normal operator sees the words once on /dev/tty. No words enter stdout/stderr.
    let path = match recovery_fd {
        Some(fd) if fd > 2 => format!("/proc/self/fd/{fd}"),
        Some(_) => return Err("Use an inherited private recovery pipe above fd 2".into()),
        None => "/dev/tty".into(),
    };
    let mut delivery = OpenOptions::new().write(true).open(path).map_err(|_| "Cannot show the recovery words. Run from a terminal or supply an inherited private recovery pipe.")?;
    #[cfg(unix)]
    if recovery_fd.is_some() {
        use std::os::unix::fs::FileTypeExt;
        if !delivery
            .metadata()
            .map_err(|_| "Cannot inspect recovery pipe")?
            .file_type()
            .is_fifo()
        {
            return Err("Recovery fd must be a private pipe, not a log or regular file".into());
        }
    }
    moss_backup::docker::export(&plan, Path::new(output), |recovery| {
        writeln!(delivery, "{}", recovery.words().join(" "))
            .and_then(|_| delivery.flush())
            .map_err(|_| "Cannot deliver the recovery words; the source remains fenced".into())
    })
}

fn main() -> ExitCode {
    match run() {
        Ok(mut report) => {
            report["ok"] = json!(true);
            println!("{report}");
            ExitCode::SUCCESS
        }
        Err(error) => {
            println!(
                "{}",
                json!({"ok":false,"code":"docker_export_refused","error":error})
            );
            ExitCode::FAILURE
        }
    }
}
