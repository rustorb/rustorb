//! `rustorb-ifr`: the rustorb Interface Repository daemon.
//!
//! ```text
//! rustorb-ifr [-start [PORT]] -load FILE... [-load-dir DIR...]
//! ```
//!
//! Reads the IFR data files (`*.ifr.json`, written by `rustorb-idl -bifr`)
//! and serves them, read-only, at `corbaloc::HOST:PORT/InterfaceRepository`.
//! PORT is 12809 unless `-start PORT` says otherwise. The data files are
//! the whole state: to change the definitions, change the files and start
//! the daemon again; the references handed out stay valid as long as the
//! port and the definitions do. ORB options (`-ORBendPoint`,
//! `-ORBendPointPublish`, ...) are accepted; with `-ignoreport` the
//! endpoints come from them only.

use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::{env, fs};

use rustorb_core::Orb;
use rustorb_ifr::{InterfaceRepository, ModelBuilder};

/// The port the daemon listens on when `-start` names none: rustorb's own
/// choice (the naming service's 2809 plus 10000), not registered with
/// IANA and not used by another service in its registry.
const DEFAULT_PORT: u16 = 12809;

/// The extension of the data files `-load-dir` reads.
const DATA_FILE_SUFFIX: &str = ".ifr.json";

const USAGE: &str = "\
usage: rustorb-ifr [-start [PORT]] [-load FILE]... [-load-dir DIR]...
                   [-ignoreport] [ORB options]

  -start [PORT]   listen on PORT (default 12809; also without -start)
  -load FILE      serve the definitions of the IFR data file FILE
                  (rustorb-idl -bifr writes them)
  -load-dir DIR   serve every *.ifr.json file in DIR
  -ignoreport     listen only on the -ORBendPoint addresses";

#[derive(Debug, PartialEq)]
enum Source {
    File(PathBuf),
    Dir(PathBuf),
}

#[derive(Debug)]
struct Args {
    port: u16,
    sources: Vec<Source>,
    ignore_port: bool,
    orb_args: Vec<String>,
}

fn parse_args(args: Vec<String>) -> Result<Args, String> {
    let mut parsed = Args {
        port: DEFAULT_PORT,
        sources: Vec::new(),
        ignore_port: false,
        orb_args: Vec::new(),
    };
    let mut iter = args.into_iter().peekable();
    while let Some(arg) = iter.next() {
        match arg.as_str() {
            "-start" => {
                if let Some(p) = iter.next_if(|p| !p.starts_with('-')) {
                    parsed.port = p.parse().map_err(|_| format!("bad port: {p}"))?;
                }
            }
            "-load" => {
                let file = iter.next().ok_or("-load needs a file")?;
                parsed.sources.push(Source::File(file.into()));
            }
            "-load-dir" => {
                let dir = iter.next().ok_or("-load-dir needs a directory")?;
                parsed.sources.push(Source::Dir(dir.into()));
            }
            "-ignoreport" => parsed.ignore_port = true,
            "-h" | "-help" | "--help" => return Err(String::new()),
            _ if arg.starts_with("-ORB") => {
                parsed.orb_args.push(arg);
                if let Some(value) = iter.next_if(|v| !v.starts_with('-')) {
                    parsed.orb_args.push(value);
                }
            }
            _ => return Err(format!("unknown option: {arg}")),
        }
    }
    if parsed.sources.is_empty() {
        return Err("no data files: give -load FILE or -load-dir DIR".into());
    }
    Ok(parsed)
}

/// The data files of `dir`, by name.
fn data_files(dir: &Path) -> Result<Vec<PathBuf>, String> {
    let entries = fs::read_dir(dir).map_err(|e| format!("cannot read {}: {e}", dir.display()))?;
    let mut files = Vec::new();
    for entry in entries {
        let entry = entry.map_err(|e| format!("cannot read {}: {e}", dir.display()))?;
        let path = entry.path();
        let is_data = path
            .file_name()
            .and_then(|n| n.to_str())
            .is_some_and(|n| n.ends_with(DATA_FILE_SUFFIX));
        if is_data && path.is_file() {
            files.push(path);
        }
    }
    files.sort();
    Ok(files)
}

fn run(args: Args) -> Result<(), String> {
    let mut builder = ModelBuilder::new();
    let mut loaded = 0;
    for source in &args.sources {
        let files = match source {
            Source::File(file) => vec![file.clone()],
            Source::Dir(dir) => {
                let files = data_files(dir)?;
                if files.is_empty() {
                    eprintln!(
                        "rustorb-ifr: warning: no *{DATA_FILE_SUFFIX} files in {}",
                        dir.display()
                    );
                }
                files
            }
        };
        for file in files {
            builder.add_file(&file).map_err(|e| e.to_string())?;
            loaded += 1;
        }
    }
    let model = builder.build().map_err(|e| e.to_string())?;

    let mut orb_args = args.orb_args;
    if !args.ignore_port
        && !orb_args
            .iter()
            .any(|a| a.starts_with("-ORBendPoint") && !a.starts_with("-ORBendPointPublish"))
    {
        orb_args.push("-ORBendPoint".into());
        orb_args.push(format!("giop:tcp::{}", args.port));
    }
    let orb = Orb::init(&mut orb_args).map_err(|e| format!("bad ORB options: {e}"))?;
    let definitions = model.len();
    let ifr = InterfaceRepository::start(&orb, model).map_err(|e| e.to_string())?;
    let ior = orb
        .object_to_string(Some(ifr.repository().object()))
        .map_err(|e| e.to_string())?;
    eprintln!("rustorb-ifr: {definitions} definitions from {loaded} data files");
    for (host, port) in orb.endpoints() {
        eprintln!("rustorb-ifr: listening as corbaloc::{host}:{port}/InterfaceRepository");
    }
    eprintln!("rustorb-ifr: repository is {ior}");
    orb.run();
    Ok(())
}

fn main() -> ExitCode {
    let args = match parse_args(env::args().skip(1).collect()) {
        Ok(args) => args,
        Err(e) => {
            if !e.is_empty() {
                eprintln!("rustorb-ifr: {e}");
            }
            eprintln!("{USAGE}");
            return ExitCode::from(2);
        }
    };
    match run(args) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("rustorb-ifr: {e}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(args: &[&str]) -> Result<Args, String> {
        parse_args(args.iter().map(|s| (*s).to_owned()).collect())
    }

    #[test]
    fn options() {
        let a = parse(&["-load", "a.ifr.json"]).unwrap();
        assert_eq!(a.port, DEFAULT_PORT);
        assert_eq!(a.sources, [Source::File("a.ifr.json".into())]);

        let a = parse(&["-start", "-load-dir", "d", "-load", "b.ifr.json"]).unwrap();
        assert_eq!(a.port, DEFAULT_PORT);
        assert_eq!(
            a.sources,
            [Source::Dir("d".into()), Source::File("b.ifr.json".into())]
        );

        let a = parse(&[
            "-start",
            "20000",
            "-load",
            "a.ifr.json",
            "-ORBendPointPublish",
            "giop:tcp:example.org:",
            "-ignoreport",
        ])
        .unwrap();
        assert_eq!(a.port, 20000);
        assert!(a.ignore_port);
        assert_eq!(a.orb_args, ["-ORBendPointPublish", "giop:tcp:example.org:"]);

        assert!(parse(&[]).unwrap_err().contains("no data files"));
        assert!(
            parse(&["-start", "x", "-load", "a"])
                .unwrap_err()
                .contains("bad port")
        );
        assert!(parse(&["-load"]).is_err());
        assert!(
            parse(&["-what", "-load", "a"])
                .unwrap_err()
                .contains("unknown")
        );
    }
}
