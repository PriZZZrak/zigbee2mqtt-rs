//! Coordinator bring-up against a real `EmberZNet` dongle.
//!
//! ```text
//! cargo run --example startup -- /dev/ttyUSB0
//! cargo run --example startup -- /dev/ttyUSB0 --permit-join
//! cargo run --example startup -- /dev/ttyUSB0 --close-join
//! cargo run --example startup -- /dev/ttyUSB0 --onoff 0x3a41 on
//! ```
//!
//! ```text
//! open serial
//!   -> ASH reset/handshake
//!   -> negotiate EZSP version
//!   -> read the NCP's EUI64
//!   -> resume the stored network
//!   -> clean shutdown
//! ```
//!
//! What it changes on the NCP: it registers endpoint 1, sets the stack
//! configuration and the trust-centre policies (joins not admitted), and
//! `networkInit` resumes a network the NCP already holds; it never forms one.
//! All of that is in the NCP's RAM, which its next reset clears (zigbee2mqtt-rs
//! resets it when it starts). Nothing here writes to the dongle's tokens, so it
//! is safe to run against a coordinator with devices joined to it.
//!
//! `--permit-join` opens the network for four minutes: the trust centre admits
//! joins and the well-known commissioning key is installed, then it reports
//! whatever callbacks arrive. The window closes after the four minutes and the
//! key expires after five; `--close-join` closes both at once and stops
//! admitting joins again.

mod args;
mod checks;

use std::time::Duration;

use args::Args;
use checks::Checklist;
use rsezsp::Ncp;
use rsezsp::ezsp::command::{GetEui64, NetworkInit};
use rsezsp::transport::serial::{SerialSettings, SerialTransport};
use rsezsp::types::network::NetworkInitBitmask;

// single threaded, as zigbee2mqtt-rs runs
#[tokio::main(flavor = "current_thread")]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    tracing_subscriber::fmt()
        .with_env_filter(std::env::var("RUST_LOG").unwrap_or_else(|_| "info".into()))
        .init();

    let args = match Args::parse(std::env::args().skip(1)) {
        Ok(args) => args,
        Err(e) => {
            eprintln!("{e}");
            std::process::exit(2);
        }
    };
    let path = args.path.clone();

    let mut step = Checklist::new();

    println!("=== rsezsp startup, {path} ===\n");

    // Flow control off: on a dongle that does not wire RTS/CTS, enabling it
    // blocks in open(2) until CTS is asserted, and no timeout can interrupt a
    // blocking syscall.
    let transport = match SerialTransport::open(&path, SerialSettings::default()) {
        Ok(transport) => {
            step.pass("serial open");
            transport
        }
        Err(e) => {
            step.fail("serial open", &e.to_string());
            step.report();
            return Ok(());
        }
    };

    // `connect` performs the ASH handshake and the version negotiation
    // together, because neither is useful alone.
    let mut ncp = match Ncp::connect(transport).await {
        Ok(ncp) => {
            step.pass("ASH reset");
            step.pass(&format!("EZSP version ({})", ncp.version()));
            ncp
        }
        Err(e) => {
            // Which of the two failed is in the error: an ASH failure names
            // ASH, a version failure names the version.
            step.fail("ASH reset / EZSP version", &e.to_string());
            step.report();
            return Ok(());
        }
    };

    // `version` is deliberately *not* sent again. It is a negotiation command,
    // and this firmware treats a second one as re-opening negotiation: every
    // command after it is answered `INVALID_COMMAND` with
    // `ERROR_VERSION_NOT_SET`. Found on hardware -- see the note in
    // `ezsp::command::Version`.

    match ncp.command(GetEui64).await {
        Ok(response) => {
            println!("   coordinator {}", response.eui64);
            step.pass("getEui64 (and correlation past the bootstrap)");
        }
        Err(e) => step.fail(
            "getEui64 (and correlation past the bootstrap)",
            &e.to_string(),
        ),
    }

    checks::register_endpoint(&mut ncp, &mut step).await;
    checks::configure_stack(&mut ncp, &mut step).await;
    checks::configure_policies(&mut ncp, &mut step).await;

    // Resumes; never forms. A failure status here means "this NCP holds no
    // network", which is information rather than an error.
    match ncp
        .command(NetworkInit {
            bitmask: NetworkInitBitmask::PARENT_INFO_IN_TOKEN,
        })
        .await
    {
        Ok(response) if response.status.is_ok() => {
            println!("   resumed the stored network");
            step.pass("networkInit (resume)");
        }
        Ok(response) => {
            println!("   no stored network to resume: {}", response.status);
            step.pass("networkInit (no network, reported cleanly)");
        }
        Err(e) => step.fail("networkInit", &e.to_string()),
    }

    if args.permit_join {
        checks::open_for_joining(&mut ncp, &mut step).await;
    }

    if args.close_join {
        checks::close_joining(&mut ncp, &mut step).await;
    }

    if let Some((node_id, on)) = args.onoff {
        println!("\n=== commanding {node_id} ===");
        checks::send_onoff(&mut ncp, node_id, on, &mut step).await;
    }

    // Callbacks that arrived during startup. A stack coming up emits at least
    // one, and seeing them proves they were not mistaken for responses.
    tokio::time::sleep(Duration::from_millis(500)).await;
    let callbacks = ncp.take_callbacks();
    if callbacks.is_empty() {
        println!("\nno callbacks during startup");
    } else {
        println!("\ncallbacks during startup:");
        for callback in &callbacks {
            println!("   {callback:?}");
        }
    }

    step.report();
    Ok(())
}
