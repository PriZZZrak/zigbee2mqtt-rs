//! `print-definition [options] <model ID>...`: the `bridge/devices` definition payload matched
//! for each model ID, as one JSON line each (used to compare scripts with herdsman-converters).
//! `print-definition --site <file>` writes the supported devices of the documentation site,
//! `print-definition --settings <file>` its settings reference.

use std::io::Write;
use std::process::ExitCode;

use std::io::BufRead;

use zigbee2mqtt_rs::print_definition::{
    PrintOptions, load_registry, print_definitions, print_with, write_site_devices,
};

const USAGE: &str = r#"Usage: print-definition [options] <model ID>...
       print-definition --site <file>
       print-definition --settings <file>
       print-definition --batch [--devices DIR]

Prints {"model_id", "definition"} (or {"model_id", "error"}) per model ID, one JSON line each.

Options:
  --manufacturer NAME   manufacturerName of the device (fingerprints)
  --app-version N       applicationVersion of the device (fingerprints)
  --sw-build-id ID      softwareBuildID of the device (fingerprints)
  --model MODEL         definition to use when no device matches (fingerprints with endpoints)
  --devices DIR         *.rhai definitions below DIR instead of the ones built into the binary
  --dummy               exposes for herdsman's dummy device (as in bridge/definitions)
  --batch               load the definitions once, then read one request per stdin line: a JSON
                        array of the arguments above (`["<model ID>", "--manufacturer", ..]`);
                        prints one JSON line per model ID, or `{"error": ..}` for a bad request
  --site FILE           write the supported devices of the documentation site (devices.json)
                        from the bundled definitions and docs/verified.yaml (run in the
                        repository root)
  --settings FILE       write the settings reference of the documentation site
                        (settings.json) from the settings' doc comments"#;

fn parse(args: &[String]) -> Result<(PrintOptions, Vec<String>), String> {
    let mut options = PrintOptions::default();
    let mut ids = vec![];
    let mut it = args.iter();
    while let Some(a) = it.next() {
        let mut value = |name: &str| it.next().cloned().ok_or(format!("{name} needs a value"));
        match a.as_str() {
            "--manufacturer" => options.manufacturer = Some(value(a)?),
            "--app-version" => {
                let v = value(a)?;
                options.app_version =
                    Some(v.parse().map_err(|_| format!("bad --app-version {v}"))?);
            }
            "--sw-build-id" => options.sw_build_id = Some(value(a)?),
            "--model" => options.model = Some(value(a)?),
            "--devices" => options.devices = Some(value(a)?.into()),
            "--dummy" => options.dummy = true,
            o if o.starts_with("--") => return Err(format!("unknown option {o}")),
            id => ids.push(id.to_string()),
        }
    }
    if ids.is_empty() {
        return Err("no model ID given".into());
    }
    Ok((options, ids))
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.iter().any(|a| a == "-h" || a == "--help") {
        let _ = writeln!(std::io::stdout(), "{USAGE}");
        return ExitCode::SUCCESS;
    }
    if let Some(i) = args.iter().position(|a| a == "--site") {
        let Some(out) = args.get(i + 1) else {
            eprintln!("error: --site needs a file\n\n{USAGE}");
            return ExitCode::from(2);
        };
        let docs = std::path::Path::new("docs");
        return match write_site_devices(docs, std::path::Path::new(out)) {
            Ok(n) => {
                eprintln!("{n} devices written to {out}");
                ExitCode::SUCCESS
            }
            Err(e) => {
                eprintln!("error: {e:#}");
                ExitCode::FAILURE
            }
        };
    }
    if let Some(i) = args.iter().position(|a| a == "--settings") {
        let Some(out) = args.get(i + 1) else {
            eprintln!("error: --settings needs a file\n\n{USAGE}");
            return ExitCode::from(2);
        };
        return write_settings(std::path::Path::new(out));
    }
    if args.iter().any(|a| a == "--batch") {
        return batch(&args);
    }
    let (options, ids) = match parse(&args) {
        Ok(p) => p,
        Err(e) => {
            eprintln!("error: {e}\n\n{USAGE}");
            return ExitCode::from(2);
        }
    };
    match print_definitions(&ids, &options, &mut std::io::stdout().lock()) {
        Ok(true) => ExitCode::SUCCESS,
        Ok(false) => ExitCode::FAILURE,
        Err(e) => {
            eprintln!("error: {e:#}");
            ExitCode::from(2)
        }
    }
}

/// `--settings`: every setting with its doc comment, type, default, restart flag and variable.
fn write_settings(out: &std::path::Path) -> ExitCode {
    let settings = app::config::settings_reference();
    let written = serde_json::to_string_pretty(&settings)
        .map_err(std::io::Error::other)
        .and_then(|json| std::fs::write(out, json + "\n"));
    match written {
        Ok(()) => {
            eprintln!("{} settings written to {}", settings.len(), out.display());
            ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!("error: {}: {e}", out.display());
            ExitCode::FAILURE
        }
    }
}

/// `--batch`: one registry, many requests (each a JSON array of arguments on a line of stdin).
fn batch(args: &[String]) -> ExitCode {
    let devices = args
        .iter()
        .position(|a| a == "--devices")
        .and_then(|i| args.get(i + 1))
        .map(std::path::PathBuf::from);
    let registry = match load_registry(devices.as_deref()) {
        Ok(r) => r,
        Err(e) => {
            eprintln!("error: {e:#}");
            return ExitCode::from(2);
        }
    };
    let mut out = std::io::stdout().lock();
    for line in std::io::stdin().lock().lines() {
        let Ok(line) = line else { break };
        let request = serde_json::from_str::<Vec<String>>(&line)
            .map_err(|e| format!("bad request: {e}"))
            .and_then(|a| parse(&a));
        let written = match request {
            Ok((options, ids)) => print_with(&registry, &ids, &options, &mut out)
                .map(|_| ())
                .map_err(|e| format!("{e:#}")),
            Err(e) => Err(e),
        };
        let flushed = match written {
            Ok(()) => out.flush(),
            Err(e) => {
                writeln!(out, "{}", serde_json::json!({ "error": e })).and_then(|()| out.flush())
            }
        };
        if flushed.is_err() {
            break;
        }
    }
    ExitCode::SUCCESS
}
