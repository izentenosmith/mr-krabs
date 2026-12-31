//! REQ-805, the 26th criterion: two devservers, each its own process with its own database, pair
//! over HTTP. Both are on 127.0.0.1 and look for each other there only, on the port 8239.

use std::io::{Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use serde_json::{Value, json};

const SEARCH_PORT: &str = "8239";
/// Only catches a hang.
const LONGEST: Duration = Duration::from_secs(30);

struct Devserver {
    process: Child,
    address: SocketAddr,
    dir: PathBuf,
}

/// It doesn't outlive its test.
impl Drop for Devserver {
    fn drop(&mut self) {
        let _ = self.process.kill();
        let _ = self.process.wait();
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

impl Devserver {
    fn start(name: &str) -> Self {
        let (whose, me) = (name.replace(' ', "-"), std::process::id());
        let dir = std::env::temp_dir().join(format!("mrk-devserver-pairing-{whose}-{me}"));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        // Free a moment ago; the devserver takes it at once.
        let free = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = free.local_addr().unwrap();
        drop(free);
        let process = Command::new(env!("CARGO_BIN_EXE_mrk-devserver"))
            .env("MRK_DB_PATH", dir.join("mrkrabs.sqlite"))
            .env("MRK_BIND", address.to_string())
            .env("MRK_COMPUTER_NAME", name)
            .env("MRK_SYNC_PORT", SEARCH_PORT)
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        let server = Self {
            process,
            address,
            dir,
        };
        let start = Instant::now();
        while TcpStream::connect(address).is_err() {
            assert!(start.elapsed() < LONGEST, "the devserver never started");
            std::thread::sleep(Duration::from_millis(50));
        }
        server
    }

    fn call(&self, command: &str, args: Value) -> (u16, Value) {
        let mut stream = TcpStream::connect(self.address).unwrap();
        stream.set_read_timeout(Some(LONGEST)).unwrap();
        let body = args.to_string();
        let head = format!(
            "POST /api/invoke/{command} HTTP/1.1\r\nhost: 127.0.0.1\r\nconnection: close\r\n\
             content-type: application/json\r\ncontent-length: {}\r\n\r\n",
            body.len()
        );
        stream.write_all((head + &body).as_bytes()).unwrap();
        let mut answer = String::new();
        stream.read_to_string(&mut answer).unwrap();
        let (head, body) = answer.split_once("\r\n\r\n").unwrap();
        let status = head.split(' ').nth(1).unwrap().parse().unwrap();
        (status, serde_json::from_str(body).unwrap())
    }
    fn ok(&self, command: &str, args: Value) -> Value {
        let (status, body) = self.call(command, args);
        assert_eq!(status, 200, "{command}: {body}");
        body
    }
    fn until(&self, what: &str, is_so: impl Fn(&Value) -> bool) -> Value {
        let start = Instant::now();
        loop {
            let now = self.ok("sync_pairing", json!({}));
            if is_so(&now) {
                return now;
            }
            assert!(start.elapsed() < LONGEST, "never {what}; it is at {now}");
            std::thread::sleep(Duration::from_millis(50));
        }
    }
    fn at(&self, step: &str) -> Value {
        self.until(step, |now| now["step"] == step)
    }
}

#[test]
fn ac26_two_devservers_pair_over_http() {
    let first = Devserver::start("Mac Primero");
    let new = Devserver::start("Mac Segundo");
    first.ok(
        "household_create",
        json!({ "input": { "name": "Hogar Inventado", "myName": "Persona Inventada",
                           "baseCurrency": "CLP", "locale": "es-CL" } }),
    );
    first.ok(
        "member_add",
        json!({ "input": { "displayName": "Pareja Inventada", "color": "member_b" } }),
    );
    first.ok("sync_pair_start", json!({}));
    let code = first.at("showingCode")["code"].clone();
    new.ok("sync_join_start", json!({}));
    let found = new.until("found", |now| now["macs"][0]["isThere"] == true);
    assert_eq!(found["macs"][0]["name"], "Mac Primero");
    let id = &found["macs"][0]["id"];
    // While it checks, everything else answers.
    new.ok(
        "sync_join_code",
        json!({ "input": { "macId": id, "code": code } }),
    );
    new.ok("app_health", json!({}));
    new.at("confirm");
    new.ok("sync_join_confirm", json!({}));
    new.at("paired");
    first.at("paired");
    for (one, other) in [(&first, "Mac Segundo"), (&new, "Mac Primero")] {
        assert_eq!(
            one.ok("sync_status", json!({})),
            json!({ "pairedMac": { "computerName": other }, "state": "unreachable",
                    "problem": null, "tooLarge": null, "lastSyncAt": null })
        );
    }
    // The shell gives each refusal its status.
    assert_eq!(first.call("sync_pair_start", json!({})).0, 409);
}
