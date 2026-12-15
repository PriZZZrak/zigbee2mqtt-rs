//! Syslog (zigbee2mqtt's winston-syslog transport, messages formatted as glossy's `Produce`):
//! RFC 3164 or RFC 5424 over UDP, TCP or a Unix datagram socket.

use std::io::{self, Write};
use std::net::{SocketAddr, TcpStream, ToSocketAddrs, UdpSocket};
use std::time::{Duration, Instant};

use anyhow::{Result, bail};
use chrono::{DateTime, Local, Utc};
use tracing_subscriber::Layer;
use tracing_subscriber::layer::Context;

use super::{Failing, Sink, Worker};
use crate::log_layer::MessageVisitor;
use app::config::SyslogSettings;

/// winston-syslog's largest UDP datagram; a longer message is sent in pieces.
const MAX_UDP_PAYLOAD: usize = 65507;
/// How long a TCP connection may take, and how long to wait before trying again.
const TCP_TIMEOUT: Duration = Duration::from_secs(5);

/// What [`open`] gives.
pub(super) enum Opened {
    Ready(Producer, SyslogSink),
    /// a protocol zigbee2mqtt has and zigbee2mqtt-rs hasn't: the warning to log
    Unsupported(String),
}

/// winston-syslog's constructor: an unknown protocol, or `unix` without `path`, is an error.
pub(super) fn open(s: &SyslogSettings) -> Result<Opened> {
    let protocol = s.protocol();
    let v6 = protocol.ends_with('6');
    let transport = match protocol {
        "udp" | "udp4" | "udp6" => {
            let bind = if v6 { "[::]:0" } else { "0.0.0.0:0" };
            Transport::Udp(UdpSocket::bind(bind)?, Target::new(s, v6))
        }
        "tcp" | "tcp4" | "tcp6" => Transport::Tcp {
            stream: None,
            target: Target::new(s, v6),
            retry_at: None,
        },
        "unix" | "unix-connect" => match &s.path {
            Some(path) => unix(path)?,
            None => bail!("`options.path` is required on unix dgram sockets."),
        },
        "tls" | "tls4" | "tls6" => {
            return Ok(Opened::Unsupported(format!(
                "Syslog over TLS (protocol '{protocol}') isn't supported by zigbee2mqtt-rs, \
                 not logging to syslog"
            )));
        }
        other => bail!("Invalid syslog protocol: {other}"),
    };
    let sink = SyslogSink {
        transport,
        failing: Failing::default(),
    };
    Ok(Opened::Ready(Producer::new(s)?, sink))
}

#[cfg(unix)]
fn unix(path: &str) -> Result<Transport> {
    let socket = std::os::unix::net::UnixDatagram::unbound()?;
    Ok(Transport::Unix(socket, path.into()))
}

#[cfg(not(unix))]
fn unix(_: &str) -> Result<Transport> {
    bail!("Unix sockets are supported on Unix only")
}

/// glossy's `Produce`: the message for a record.
pub(super) struct Producer {
    rfc3164: bool,
    facility: u8,
    /// winston-syslog's `localhost`
    host: String,
    app: String,
    /// shown only when it starts with a number other than 0 (glossy `parseInt`)
    pid: String,
    eol: String,
}

impl Producer {
    fn new(s: &SyslogSettings) -> Result<Self> {
        let Some(facility) = facility(s.facility()) else {
            bail!("Invalid syslog facility: {}", s.facility());
        };
        Ok(Self {
            rfc3164: s.rfc3164(),
            facility,
            host: s.localhost().trim().to_string(),
            app: s.app_name().trim().to_string(),
            pid: s
                .pid
                .clone()
                .unwrap_or_else(|| std::process::id().to_string()),
            eol: s.eol.clone().unwrap_or_default(),
        })
    }

    /// `severity`: 3 error, 4 warning, 6 info, 7 debug.
    fn message(&self, severity: u8, text: &str, now: DateTime<Local>) -> String {
        let pri = u16::from(self.facility) * 8 + u16::from(severity);
        let pid = js_parse_int(&self.pid)
            .filter(|p| *p != 0)
            .map(|_| &self.pid);
        let head = if self.rfc3164 {
            let mut parts = vec![format!("<{pri}>{}", now.format("%b %e %H:%M:%S"))];
            parts.push(self.host.clone());
            if !self.app.is_empty() {
                parts.push(match pid {
                    Some(pid) => format!("{}[{}]:", self.app, pid.trim()),
                    None => format!("{}:", self.app),
                });
            }
            parts.retain(|p| !p.is_empty());
            parts.join(" ")
        } else {
            let date = now.with_timezone(&Utc).format("%Y-%m-%dT%H:%M:%S%.3fZ");
            let dash = |s: &str| {
                if s.is_empty() {
                    "-".to_string()
                } else {
                    s.to_string()
                }
            };
            let pid = pid.map_or_else(|| "-".into(), |p| p.trim().to_string());
            format!(
                "<{pri}>1 {date} {} {} {pid} - -",
                dash(&self.host),
                dash(&self.app)
            )
        };
        format!("{head} {text}{}", self.eol)
    }
}

/// glossy's facility names (or a number below 24).
fn facility(name: &str) -> Option<u8> {
    const NAMES: [&str; 24] = [
        "kern", "user", "mail", "daemon", "auth", "syslog", "lpr", "news", "uucp", "clock", "sec",
        "ftp", "ntp", "audit", "alert", "", "local0", "local1", "local2", "local3", "local4",
        "local5", "local6", "local7",
    ];
    if let Ok(n) = name.parse::<u8>() {
        return (n < 24).then_some(n);
    }
    let name = name.to_ascii_lowercase();
    let index = NAMES.iter().position(|n| !n.is_empty() && *n == name)?;
    u8::try_from(index).ok()
}

/// JavaScript `parseInt(text, 10)` for a non-negative number: the leading digits.
fn js_parse_int(text: &str) -> Option<u64> {
    let text = text.trim_start();
    let text = text.strip_prefix('+').unwrap_or(text);
    let digits: String = text.chars().take_while(char::is_ascii_digit).collect();
    digits.parse().ok()
}

/// Formats each record and hands it to the syslog thread.
pub(super) struct SyslogLayer {
    producer: Producer,
    worker: Worker,
}

impl SyslogLayer {
    pub(super) fn new(producer: Producer, worker: Worker) -> Self {
        Self { producer, worker }
    }
}

impl<S: tracing::Subscriber> Layer<S> for SyslogLayer {
    fn on_event(&self, event: &tracing::Event<'_>, _: Context<'_, S>) {
        let severity = match *event.metadata().level() {
            tracing::Level::ERROR => 3,
            tracing::Level::WARN => 4,
            tracing::Level::INFO => 6,
            _ => 7,
        };
        let text = MessageVisitor::of(event);
        let message = self.producer.message(severity, &text, Local::now());
        self.worker.send(message.into_bytes());
    }
}

/// Where the messages go.
enum Transport {
    Udp(UdpSocket, Target),
    /// winston-syslog writes each message as it is, without framing
    Tcp {
        stream: Option<TcpStream>,
        target: Target,
        /// after a failed connection: messages until then are dropped
        retry_at: Option<Instant>,
    },
    #[cfg(unix)]
    Unix(std::os::unix::net::UnixDatagram, std::path::PathBuf),
}

/// The syslog server's address, resolved on first use and again after a failure.
struct Target {
    host: String,
    port: u16,
    v6: bool,
    addr: Option<SocketAddr>,
}

impl Target {
    fn new(s: &SyslogSettings, v6: bool) -> Self {
        Self {
            host: s.host().to_string(),
            port: s.port(),
            v6,
            addr: None,
        }
    }

    fn resolve(&mut self) -> io::Result<SocketAddr> {
        if let Some(addr) = self.addr {
            return Ok(addr);
        }
        let addr = (self.host.as_str(), self.port)
            .to_socket_addrs()?
            .find(|a| a.is_ipv6() == self.v6)
            .ok_or_else(|| {
                let family = if self.v6 { 6 } else { 4 };
                io::Error::other(format!("{} has no IPv{family} address", self.host))
            })?;
        self.addr = Some(addr);
        Ok(addr)
    }
}

pub(super) struct SyslogSink {
    transport: Transport,
    failing: Failing,
}

impl SyslogSink {
    fn send(&mut self, bytes: &[u8]) -> io::Result<()> {
        match &mut self.transport {
            Transport::Udp(socket, target) => {
                let addr = target.resolve()?;
                for chunk in bytes.chunks(MAX_UDP_PAYLOAD) {
                    if let Err(e) = socket.send_to(chunk, addr) {
                        target.addr = None;
                        return Err(e);
                    }
                }
                Ok(())
            }
            Transport::Tcp {
                stream,
                target,
                retry_at,
            } => {
                if stream.is_none() {
                    if retry_at.is_some_and(|at| Instant::now() < at) {
                        return Ok(());
                    }
                    match connect(target) {
                        Ok(connected) => *stream = Some(connected),
                        Err(e) => {
                            *retry_at = Some(Instant::now() + TCP_TIMEOUT);
                            return Err(e);
                        }
                    }
                }
                let result = stream.as_mut().map_or(Ok(()), |s| s.write_all(bytes));
                if result.is_err() {
                    *stream = None;
                }
                result
            }
            #[cfg(unix)]
            Transport::Unix(socket, path) => socket.send_to(bytes, &*path).map(|_| ()),
        }
    }
}

fn connect(target: &mut Target) -> io::Result<TcpStream> {
    let addr = target.resolve()?;
    let stream = TcpStream::connect_timeout(&addr, TCP_TIMEOUT).inspect_err(|_| {
        target.addr = None;
    })?;
    stream.set_write_timeout(Some(TCP_TIMEOUT))?;
    stream.set_nodelay(true)?;
    Ok(stream)
}

impl Sink for SyslogSink {
    fn write(&mut self, bytes: &[u8]) {
        let result = self.send(bytes);
        self.failing
            .report(result, || "Sending the log to syslog".to_string());
    }

    fn flush(&mut self) {}
}

#[cfg(test)]
mod tests {
    use chrono::TimeZone;
    use serde_json::json;

    use super::*;

    fn settings(options: serde_json::Value) -> SyslogSettings {
        serde_json::from_value(options).unwrap()
    }

    fn producer(options: serde_json::Value) -> Producer {
        Producer::new(&settings(options)).unwrap()
    }

    fn at(day: u32) -> DateTime<Local> {
        Local.with_ymd_and_hms(2026, 3, day, 9, 5, 1).unwrap()
    }

    /// glossy `Produce` (RFC 3164) as winston-syslog calls it with zigbee2mqtt's options:
    /// `<PRI>Mmm dd HH:MM:SS host app[pid]: message`, local0 (16) * 8 + severity.
    #[test]
    fn bsd_messages_are_glossy_s() {
        let p = producer(json!({"pid": "42"}));
        assert_eq!(
            p.message(6, "z2m: Started", at(7)),
            "<134>Mar  7 09:05:01 localhost Zigbee2MQTT[42]: z2m: Started"
        );
        assert_eq!(
            p.message(3, "z2m: Failed", at(17)),
            "<131>Mar 17 09:05:01 localhost Zigbee2MQTT[42]: z2m: Failed"
        );
        let p = producer(
            json!({"pid": "none", "localhost": "", "app_name": "z2m", "eol": "\n", "facility": "user"}),
        );
        assert_eq!(
            p.message(4, "zh:ember: slow", at(7)),
            "<12>Mar  7 09:05:01 z2m: zh:ember: slow\n"
        );
    }

    /// RFC 5424: `<PRI>1 date host app pid msgid sd message`.
    #[test]
    fn rfc5424_messages() {
        let p = producer(json!({"type": 5424, "pid": "42", "facility": "local7"}));
        let now = at(7);
        let date = now.with_timezone(&Utc).format("%Y-%m-%dT%H:%M:%S%.3fZ");
        assert_eq!(
            p.message(7, "z2m: x", now),
            format!("<191>1 {date} localhost Zigbee2MQTT 42 - - z2m: x")
        );
        let p = producer(json!({"type": "5424", "pid": "0", "localhost": ""}));
        assert!(
            p.message(6, "z2m: x", now)
                .ends_with(" - Zigbee2MQTT - - - z2m: x")
        );
    }

    #[test]
    fn protocols_are_winston_syslog_s() {
        let opened = |options| open(&settings(options));
        assert!(matches!(opened(json!({})), Ok(Opened::Ready(..))));
        assert!(matches!(
            opened(json!({"protocol": "tcp4"})),
            Ok(Opened::Ready(..))
        ));
        assert!(matches!(
            opened(json!({"protocol": "tls4"})),
            Ok(Opened::Unsupported(_))
        ));
        let error = |options| opened(options).err().unwrap().to_string();
        assert_eq!(
            error(json!({"protocol": "sctp"})),
            "Invalid syslog protocol: sctp"
        );
        assert_eq!(
            error(json!({"protocol": "unix"})),
            "`options.path` is required on unix dgram sockets."
        );
        assert_eq!(
            error(json!({"facility": "local9"})),
            "Invalid syslog facility: local9"
        );
    }

    #[test]
    fn udp_messages_reach_the_server() {
        let server = UdpSocket::bind("127.0.0.1:0").unwrap();
        let port = server.local_addr().unwrap().port();
        let options = json!({"host": "127.0.0.1", "port": port});
        let Ok(Opened::Ready(_, mut sink)) = open(&settings(options)) else {
            panic!("opened");
        };
        sink.write(b"<134>hello");
        let mut buf = [0; 64];
        let n = server.recv(&mut buf).unwrap();
        assert_eq!(&buf[..n], b"<134>hello");
    }
}
