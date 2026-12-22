//! The egress broker against the vaultsim HTTP double (docs/20 §9, docs/14 §6).
//!
//! The worker side is the product's `BrokerSink`: it writes encrypted batches
//! and waits for the responses. The broker drains the queue in another thread
//! and talks HTTP to `python -m vaultsim serve` on 127.0.0.1. Nothing is faked
//! between the two: the records end in the double's database and are read back
//! through the API.

use std::collections::BTreeMap;
use std::io::BufRead;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;

use crucible_broker::{drain, Credentials, Destination};
use crucible_core::age::Identity as AgeIdentity;
use crucible_core::contract::{Host, Identity, IdentityKind};
use crucible_core::sink::{LoadMode, Record, Sink, TargetKey};
use crucible_load::broker::{
    BrokerQueue, BrokerSink, BrokerSinkConfig, DestinationWriter, RecordStatus,
};

fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(Path::parent)
        .expect("the repository root")
        .to_path_buf()
}

fn testdata() -> PathBuf {
    std::env::var_os("CRUCIBLE_TESTDATA")
        .map(PathBuf::from)
        .unwrap_or_else(|| repo_root().join("testdata"))
}

fn python() -> String {
    std::env::var("CRUCIBLE_VAULTSIM_PYTHON").unwrap_or_else(|_| "python".to_string())
}

fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("crucible-broker-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("the scratch directory");
    dir
}

/// `python -m vaultsim serve` on a free loopback port; killed on drop.
struct Double {
    child: Child,
    url: String,
}

impl Double {
    fn start(db: &Path) -> Double {
        let mut child = Command::new(python())
            .args(["-m", "vaultsim", "serve"])
            .arg(db)
            .args([
                "--port",
                "0",
                "--user",
                "broker.test",
                "--password",
                "secret",
            ])
            .env("PYTHONPATH", repo_root().join("testdata").join("vaultsim"))
            .stdout(Stdio::piped())
            .stderr(Stdio::inherit())
            .spawn()
            .expect("the vaultsim double starts (set CRUCIBLE_VAULTSIM_PYTHON)");
        let stdout = child.stdout.take().expect("its output");
        let mut text = String::new();
        for line in std::io::BufReader::new(stdout).lines() {
            let line = line.expect("a line");
            text.push_str(&line);
            if line.starts_with('}') {
                break;
            }
        }
        let banner: serde_json::Value = serde_json::from_str(&text).expect("the banner");
        let url = banner["url"].as_str().expect("a url").to_string();
        Double { child, url }
    }
}

impl Drop for Double {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// The broker of the test: drains the queue until it is stopped.
struct Broker {
    stop: Arc<AtomicBool>,
    handle: Option<std::thread::JoinHandle<u64>>,
}

impl Broker {
    fn start(queue: PathBuf, identity: AgeIdentity, url: &str) -> Broker {
        let stop = Arc::new(AtomicBool::new(false));
        let flag = Arc::clone(&stop);
        let mut destination = Destination::new(
            url,
            "26.1",
            Credentials {
                user: "broker.test".to_string(),
                password: "secret".to_string(),
            },
        )
        .expect("the destination");
        let handle = std::thread::spawn(move || {
            let recipient = identity.recipient();
            let mut answered = 0;
            while !flag.load(Ordering::Relaxed) {
                answered += drain(&queue, &identity, &recipient, &mut destination)
                    .expect("the broker drains the queue")
                    .answered;
                std::thread::sleep(Duration::from_millis(20));
            }
            answered
        });
        Broker {
            stop,
            handle: Some(handle),
        }
    }

    fn stop(mut self) -> u64 {
        self.stop.store(true, Ordering::Relaxed);
        self.handle
            .take()
            .expect("running")
            .join()
            .expect("the broker thread")
    }
}

fn identity() -> Identity {
    Identity {
        kind: IdentityKind::Http,
        dsn: Some("http://127.0.0.1".to_string()),
        schema: None,
        api_version: Some("26.1".to_string()),
        remote_id: Some("vaultsim".to_string()),
        hosts: vec![Host {
            host: "127.0.0.1".to_string(),
            port: 0,
        }],
        extra: BTreeMap::new(),
    }
}

fn sink(queue: &Path, age: &AgeIdentity, sink: &str) -> BrokerSink {
    BrokerSink::new(
        BrokerQueue::new(queue, age.recipient(), age.clone())
            .expect("the queue")
            .with_wait(Duration::from_secs(30)),
        BrokerSinkConfig {
            identity: identity(),
            identity_label: "test".to_string(),
            sink: sink.to_string(),
            run_id: "run_1".to_string(),
            plan_hash: "b3:plan".to_string(),
            tranches: vec!["SITE/SITE/b0/T1".to_string()],
            max_batch_records: Some(2),
        },
    )
}

fn record(key: &str, name: &str) -> Record {
    Record {
        key: TargetKey::Idempotency(key.to_string()),
        fields: vec![("name__v".to_string(), format!("\"{name}\"").into_bytes())],
    }
}

#[test]
#[ignore = "needs the vaultsim double (CRUCIBLE_VAULTSIM_PYTHON) and testdata/V_vault/vault.db"]
fn the_broker_loads_and_reads_back_object_records_through_the_double() {
    let dir = scratch("double");
    let db = dir.join("vault.db");
    std::fs::copy(testdata().join("V_vault").join("vault.db"), &db).expect("the vault is copied");
    let double = Double::start(&db);
    let queue = dir.join("queue");
    let age = AgeIdentity::generate();
    let broker = Broker::start(queue.clone(), age.clone(), &double.url);
    let mut objects = sink(&queue, &age, "sink_vault_objects");

    let keys = ["cr1-site-014", "cr1-site-015", "cr1-site-016"];
    let records: Vec<Record> = keys
        .iter()
        .enumerate()
        .map(|(index, key)| record(key, &format!("Site 01{}", index + 4)))
        .collect();
    // Two records per batch: two batches, both answered by the destination.
    let first = DestinationWriter::write(
        &mut objects,
        "site_migration__c",
        LoadMode::Upsert,
        &records,
    )
    .expect("the first load");
    assert_eq!(first.len(), 2, "one outcome vector per batch");
    let statuses: Vec<RecordStatus> = first
        .iter()
        .flatten()
        .map(|outcome| outcome.status)
        .collect();
    assert_eq!(statuses, vec![RecordStatus::Created; 3]);

    // The same values again: the destination warns, nothing changes.
    let again = DestinationWriter::write(
        &mut objects,
        "site_migration__c",
        LoadMode::Upsert,
        &records,
    )
    .expect("the second load");
    assert!(again
        .iter()
        .flatten()
        .all(|outcome| outcome.status == RecordStatus::Unchanged));

    // One value changed: that record is updated.
    let changed = vec![record("cr1-site-015", "Site 015 (renamed)")];
    let updated = DestinationWriter::write(
        &mut objects,
        "site_migration__c",
        LoadMode::Upsert,
        &changed,
    )
    .expect("the third load");
    assert_eq!(updated[0][0].status, RecordStatus::Updated);

    // Read back through the API: the three are there, an unknown key is not.
    let mut asked: Vec<TargetKey> = keys
        .iter()
        .map(|key| TargetKey::Idempotency(key.to_string()))
        .collect();
    asked.push(TargetKey::Idempotency("cr1-never-sent".to_string()));
    let back = Sink::read_back(&objects, "site_migration__c", &asked).expect("the read back");
    assert_eq!(back.records.len(), 3);
    assert_eq!(
        back.missing,
        vec![TargetKey::Idempotency("cr1-never-sent".to_string())]
    );

    // A sink this broker does not send: every record comes back not sent.
    // (Its own queue: batch ids are numbered per sink.)
    let edc_queue = dir.join("queue-edc");
    let edc_broker = Broker::start(edc_queue.clone(), age.clone(), &double.url);
    let mut edc = sink(&edc_queue, &age, "sink_edc_api");
    let refused = DestinationWriter::write(&mut edc, "subject", LoadMode::Upsert, &records[..1])
        .expect("answered");
    assert_eq!(refused[0][0].status, RecordStatus::NotSent);
    assert_eq!(edc_broker.stop(), 1);

    let answered = broker.stop();
    assert!(answered >= 6, "the broker answered {answered} batches");
    // Every batch and every response on disk is encrypted.
    for side in ["batches", "responses"] {
        for entry in std::fs::read_dir(queue.join(side))
            .expect("the queue")
            .flatten()
        {
            let bytes = std::fs::read(entry.path()).expect("a file");
            assert!(
                bytes.starts_with(b"age-encryption.org/v1\n"),
                "{side}: {:?}",
                entry.path()
            );
        }
    }
    drop(double);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_remote_or_tls_destination_is_refused() {
    let credentials = Credentials {
        user: "u".to_string(),
        password: "p".to_string(),
    };
    for url in [
        "https://vault.example:443",
        "http://vault.example:80",
        "http://192.168.1.10:8765",
    ] {
        assert!(
            Destination::new(url, "26.1", credentials.clone()).is_err(),
            "{url}"
        );
    }
}
