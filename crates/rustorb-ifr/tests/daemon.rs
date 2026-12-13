//! The `rustorb-ifr` daemon: started as a process, found by clients
//! through `-ORBInitRef` and `-ORBDefaultInitRef`.

use std::io::{BufRead, BufReader};
use std::net::TcpListener;
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::mpsc;
use std::thread;
use std::time::Duration;

use rustorb_core::{Orb, SystemExceptionKind};
use rustorb_ifr::client::{self, Definition};

fn free_port() -> u16 {
    TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port()
}

fn data(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/data")
        .join(name)
}

/// The daemon, killed when dropped.
struct Daemon {
    child: Child,
    /// What it wrote to stderr until it listened.
    log: Vec<String>,
}

impl Drop for Daemon {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// Starts the daemon with `args` and waits until it listens.
fn start(args: &[&str]) -> Daemon {
    let mut child = Command::new(env!("CARGO_BIN_EXE_rustorb-ifr"))
        .args(args)
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let stderr = child.stderr.take().unwrap();
    let (tx, rx) = mpsc::channel();
    thread::spawn(move || {
        for line in BufReader::new(stderr).lines() {
            let Ok(line) = line else { break };
            if tx.send(line).is_err() {
                break;
            }
        }
    });
    // Killed by the drop if the daemon does not start.
    let mut daemon = Daemon {
        child,
        log: Vec::new(),
    };
    loop {
        match rx.recv_timeout(Duration::from_secs(30)) {
            Ok(line) => {
                let done = line.contains("repository is IOR:");
                daemon.log.push(line);
                if done {
                    return daemon;
                }
            }
            Err(_) => panic!("rustorb-ifr did not start: {:?}", daemon.log),
        }
    }
}

/// Runs the daemon with `args`, which should make it fail, and returns its
/// exit code and stderr.
fn fail(args: &[&str]) -> (Option<i32>, String) {
    let out = Command::new(env!("CARGO_BIN_EXE_rustorb-ifr"))
        .args(args)
        .output()
        .unwrap();
    (
        out.status.code(),
        String::from_utf8_lossy(&out.stderr).into_owned(),
    )
}

fn client(args: &[String]) -> Orb {
    Orb::init(&mut args.to_vec()).unwrap()
}

#[test]
fn serves_the_data_files_and_is_found_by_initial_reference() {
    let port = free_port();
    let dir = data("");
    let daemon = start(&[
        "-start",
        &port.to_string(),
        "-load-dir",
        dir.to_str().unwrap(),
    ]);
    assert!(
        daemon.log.iter().any(|l| l.contains("from 4 data files")),
        "{:?}",
        daemon.log
    );
    assert!(
        daemon
            .log
            .iter()
            .any(|l| l.ends_with(&format!(":{port}/InterfaceRepository"))),
        "{:?}",
        daemon.log
    );

    let by_init_ref = client(&[
        "-ORBInitRef".into(),
        format!("InterfaceRepository=corbaloc::127.0.0.1:{port}/InterfaceRepository"),
    ]);
    let by_default = client(&[
        "-ORBDefaultInitRef".into(),
        format!("corbaloc::127.0.0.1:{port}"),
    ]);
    for orb in [&by_init_ref, &by_default] {
        let repo = client::resolve_repository(orb).unwrap();
        let def = repo
            .lookup_id("IDL:omg.org/CosNaming/NameComponent:1.0")
            .unwrap()
            .expect("NameComponent");
        assert!(matches!(
            Definition::of(def).unwrap(),
            Definition::Struct(_)
        ));
        assert!(
            repo.lookup_id("IDL:rustorb.org/InteropTest:1.0")
                .unwrap()
                .is_some()
        );
        assert!(repo.lookup_id("IDL:Nowhere:1.0").unwrap().is_none());
        // Read-only.
        let err = repo.create_module("IDL:M:1.0", "M", "1.0").unwrap_err();
        assert_eq!(err.kind(), Some(SystemExceptionKind::NO_IMPLEMENT), "{err}");
    }

    // The IOR the daemon printed works too.
    let ior = daemon
        .log
        .iter()
        .find_map(|l| {
            l.split_once("repository is ")
                .map(|(_, ior)| ior.to_owned())
        })
        .unwrap();
    let repo = client::repository_at(&by_init_ref, &ior).unwrap();
    assert!(
        repo.lookup_id("IDL:omg.org/CosNaming:1.0")
            .unwrap()
            .is_some()
    );
}

#[test]
fn files_one_by_one() {
    let port = free_port();
    let file = data("CosNaming.ifr.json");
    let _daemon = start(&[
        "-load",
        file.to_str().unwrap(),
        "-ORBendPoint",
        &format!("giop:tcp:127.0.0.1:{port}"),
    ]);
    let orb = client(&[]);
    let repo = client::repository_at(
        &orb,
        &format!("corbaloc::127.0.0.1:{port}/InterfaceRepository"),
    )
    .unwrap();
    assert!(
        repo.lookup_id("IDL:omg.org/CosNaming/NameComponent:1.0")
            .unwrap()
            .is_some()
    );
    assert!(
        repo.lookup_id("IDL:rustorb.org/InteropTest:1.0")
            .unwrap()
            .is_none()
    );
}

#[test]
fn bad_arguments_and_files() {
    let (code, err) = fail(&[]);
    assert_eq!(code, Some(2));
    assert!(err.contains("no data files"), "{err}");

    let (code, err) = fail(&["-load", "/nonexistent/x.ifr.json"]);
    assert_eq!(code, Some(1));
    assert!(err.contains("x.ifr.json"), "{err}");

    let (code, err) = fail(&["-load-dir", "/nonexistent-dir"]);
    assert_eq!(code, Some(1));
    assert!(err.contains("nonexistent-dir"), "{err}");
}
