//! Running the program and talking to its WebSocket API, for the tests in this directory.

use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::time::Duration;

use futures::StreamExt;
use serde_json::Value as Json;
use tokio_tungstenite::tungstenite::Message;

/// The running program, killed when the test ends.
pub struct Server(pub Child);

impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.0.kill();
    }
}

pub fn free_port() -> u16 {
    std::net::TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port()
}

/// Runs the binary on the data directory `dir`, with more arguments and environment variables.
/// It uses the bundled definitions: `--devices` evaluates every script, 2 s of CPU for each start.
pub fn spawn(dir: &Path, args: &[&str], env: &[(&str, &str)]) -> Server {
    let child = Command::new(env!("CARGO_BIN_EXE_zigbee2mqtt-rs"))
        .args(["--data", dir.to_str().unwrap()])
        // seconds become a few hundredths; the lengths are tested in process, on a paused clock
        .args(["--pause-scale", "0.02"])
        .args(args)
        .envs(env.iter().copied())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    Server(child)
}

pub type Ws =
    tokio_tungstenite::WebSocketStream<tokio_tungstenite::MaybeTlsStream<tokio::net::TcpStream>>;

/// Waits up to 20 s for the program to listen.
pub async fn connect(url: &str) -> Ws {
    for _ in 0..2000 {
        if let Ok((ws, _)) = tokio_tungstenite::connect_async(url).await {
            return ws;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    panic!("could not connect to {url}");
}

/// The next message (topic, payload) within `timeout`.
pub async fn next_within(ws: &mut Ws, timeout: Duration) -> Option<(String, Json)> {
    loop {
        match tokio::time::timeout(timeout, ws.next()).await {
            Ok(Some(Ok(Message::Text(t)))) => {
                let v: Json = serde_json::from_str(&t).unwrap();
                return Some((
                    v["topic"].as_str().unwrap().to_string(),
                    v["payload"].clone(),
                ));
            }
            Ok(Some(Ok(_))) => continue,
            _ => return None,
        }
    }
}
