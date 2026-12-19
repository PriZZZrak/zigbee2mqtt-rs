//! The console's and the file's line: tracing's full format with the record's namespace
//! (as `bridge/logging` and syslog name it) in place of its target.

use std::fmt;

use tracing_subscriber::fmt::format::Writer;
use tracing_subscriber::fmt::time::{FormatTime, SystemTime};
use tracing_subscriber::fmt::{FmtContext, FormatEvent, FormatFields};
use tracing_subscriber::registry::LookupSpan;

use crate::log_layer::MessageVisitor;

/// `<time> <LEVEL> <namespace>: <message> <fields>`, coloured when the writer takes colours.
pub(super) struct NamespaceFormat;

impl<S, N> FormatEvent<S, N> for NamespaceFormat
where
    S: tracing::Subscriber + for<'a> LookupSpan<'a>,
    N: for<'a> FormatFields<'a> + 'static,
{
    fn format_event(
        &self,
        _: &FmtContext<'_, S, N>,
        mut writer: Writer<'_>,
        event: &tracing::Event<'_>,
    ) -> fmt::Result {
        let ansi = writer.has_ansi_escapes();
        let paint = |code: &'static str| if ansi { code } else { "" };
        let reset = paint("\x1b[0m");

        write!(writer, "{}", paint("\x1b[2m"))?;
        SystemTime.format_time(&mut writer)?;
        write!(writer, "{reset} ")?;

        let level = *event.metadata().level();
        let colour = match level {
            tracing::Level::ERROR => "\x1b[31m",
            tracing::Level::WARN => "\x1b[33m",
            tracing::Level::INFO => "\x1b[32m",
            tracing::Level::DEBUG => "\x1b[34m",
            tracing::Level::TRACE => "\x1b[35m",
        };
        write!(writer, "{}{level:>5}{reset} ", paint(colour))?;

        let record = MessageVisitor::record(event);
        let namespace = record.namespace(event);
        write!(writer, "{}{namespace}:{reset} ", paint("\x1b[2m"))?;
        write_escaped(&mut writer, &record.message)?;
        write_escaped(&mut writer, &record.fields)?;
        writeln!(writer)
    }
}

/// Writes `text` with the characters that start or end a terminal's escape sequences escaped, as
/// tracing's formatter does: names and payloads come from devices and MQTT clients.
fn write_escaped(writer: &mut Writer<'_>, text: &str) -> fmt::Result {
    for c in text.chars() {
        match c {
            '\x07' | '\x08' | '\x0c' | '\x1b' | '\x7f' => {
                write!(writer, "\\x{:02x}", u32::from(c))?;
            }
            '\u{80}'..='\u{9f}' => write!(writer, "\\u{{{:x}}}", u32::from(c))?,
            _ => writer.write_char(c)?,
        }
    }
    Ok(())
}
