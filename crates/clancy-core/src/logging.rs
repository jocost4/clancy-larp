//! One tracing setup for every binary.
//!
//! Filter with `CLANCY_LOG` (falls back to `RUST_LOG`), e.g.
//! `CLANCY_LOG=clancy_loader=trace,info`. A plain release build logs info
//! and above whatever the filter asks for; a build with the `diagnostics`
//! feature can log every level and by default logs the layer's own debug
//! lines too.
//!
//! # Levels
//!
//! - `error`: something failed and has consequences the layer cannot
//!   cover (the device is removed, a call with no fallback fails).
//! - `warn`: something went wrong or is not supported and the layer fell
//!   back in a way that may show (a feature refused, a file missing, a view
//!   left null). Once per kind, with a count if it repeats; never for an
//!   expected event.
//! - `info`, what a release build shows: what is running (build, console,
//!   title, device, the settings and switches in effect, the upscaler),
//!   milestones (the world is running, the title exited), and the periodic
//!   frame line with the presents' timing. A few dozen lines at the start,
//!   then a few lines each report.
//! - `debug`, what a diagnostics build shows: the periodic reports of
//!   counters, once-per-kind notes, the debugging switches' states, and
//!   events that come at most a few hundred times a run.
//! - `trace`: one line per object, call or frame beyond that; shown only
//!   when `CLANCY_LOG` asks for it.
//!
//! # Form
//!
//! - A message starts with its subject and a colon (`copy queue: ...`,
//!   `pipelines: ...`): the thing it is about, in plain words, not the
//!   module, which the target already names.
//! - Then what happened, in plain words. A report says what it counts and
//!   over what (`per frame`, `since the last line`).
//! - Every number has a label and a unit (`sent 12.3 MB/frame`,
//!   `waited 0.4 ms`); identifiers are fields (`hash=...`).
//! - No history and no commentary: no "as before", run names, or why the
//!   code is as it is. That is for comments.
//! - A count that shows a wrong premise when it is not 0 says `expected 0`.
//! - A long report continues on lines indented two spaces; no line much
//!   past 200 characters.

use std::io::Write;

use tracing_subscriber::EnvFilter;
use tracing_subscriber::filter::LevelFilter;
use tracing_subscriber::layer::SubscriberExt;
use tracing_subscriber::util::SubscriberInitExt;

/// The most verbose level this build can log.
const CAP: LevelFilter = if cfg!(feature = "diagnostics") {
    LevelFilter::TRACE
} else {
    LevelFilter::INFO
};

/// The filter without `CLANCY_LOG`: info, and in a diagnostics build the
/// debug lines of the layer's own crates (every target starting `clancy`).
const DEFAULT: &str = if cfg!(feature = "diagnostics") {
    "info,clancy=debug"
} else {
    "info"
};

pub fn init() {
    let filter = filter(
        std::env::var("CLANCY_LOG").ok(),
        std::env::var("RUST_LOG").ok(),
    );
    let _ = tracing_subscriber::registry()
        .with(CAP)
        .with(filter)
        .with(
            tracing_subscriber::fmt::layer()
                .with_target(true)
                .with_writer(std::io::stderr),
        )
        .try_init();
}

/// The filter `CLANCY_LOG`'s value asks for, else `RUST_LOG`'s, else
/// [`DEFAULT`]. Surrounding whitespace goes, as cmd keeps it (`set
/// CLANCY_LOG=info && ...` stores `"info "`, which the filter would read as a
/// target named `info `), and an empty value is as unset (the filter reads
/// it as no level at all, not even errors). A value that is set but does not
/// parse is reported on stderr (tracing is not installed yet) before
/// [`DEFAULT`] is used.
fn filter(clancy: Option<String>, rust: Option<String>) -> EnvFilter {
    filter_to(clancy, rust, &mut std::io::stderr())
}

/// [`filter`], with the warning for an unparseable value going to `warn`.
/// Write errors are ignored so a closed or detached stderr (a GUI launch
/// without a console) never turns a bad env value into a panic.
fn filter_to(clancy: Option<String>, rust: Option<String>, warn: &mut impl Write) -> EnvFilter {
    let Some(v) = [clancy, rust]
        .into_iter()
        .flatten()
        .map(|v| v.trim().to_owned())
        .find(|v| !v.is_empty())
    else {
        return EnvFilter::new(DEFAULT);
    };
    EnvFilter::try_new(&v).unwrap_or_else(|_| {
        let _ = writeln!(
            warn,
            "clancy: CLANCY_LOG/RUST_LOG value {v:?} could not be parsed; using the default filter"
        );
        EnvFilter::new(DEFAULT)
    })
}

#[cfg(test)]
mod tests {
    use super::{DEFAULT, filter, filter_to};
    use std::io::Write;
    use tracing_subscriber::filter::LevelFilter;

    fn read(clancy: Option<&str>, rust: Option<&str>) -> String {
        filter(clancy.map(str::to_owned), rust.map(str::to_owned)).to_string()
    }

    #[test]
    fn an_empty_value_is_as_unset() {
        assert_eq!(read(Some(""), None), DEFAULT);
        assert_eq!(read(Some("  "), None), DEFAULT);
        assert_eq!(read(Some(""), Some("warn")), "warn");
        let off = filter(Some(String::new()), None).max_level_hint();
        assert_ne!(
            off,
            Some(LevelFilter::OFF),
            "an empty CLANCY_LOG must not silence every line"
        );
    }

    #[test]
    fn the_spaces_cmd_keeps_are_not_part_of_the_filter() {
        assert_eq!(read(Some("info "), None), "info");
        assert_eq!(
            read(Some("clancy_loader=trace,info "), None),
            "clancy_loader=trace,info"
        );
        assert_eq!(read(None, Some(" debug\r")), "debug");
    }

    #[test]
    fn clancy_log_wins_over_rust_log() {
        assert_eq!(read(Some("warn"), Some("trace")), "warn");
        assert_eq!(read(None, Some("trace")), "trace");
        assert_eq!(read(None, None), DEFAULT);
    }

    fn read_warning(clancy: Option<&str>, rust: Option<&str>) -> (String, String) {
        let mut buf = Vec::new();
        let f = filter_to(clancy.map(str::to_owned), rust.map(str::to_owned), &mut buf);
        (f.to_string(), String::from_utf8(buf).expect("UTF-8 warning"))
    }

    #[test]
    fn an_unparseable_value_warns_and_falls_back_to_default() {
        let (filter, warning) = read_warning(Some("clancy_gpu=trac"), None);
        assert_eq!(filter, DEFAULT);
        assert!(warning.contains("\"clancy_gpu=trac\""));
        assert!(warning.contains("default filter"));
    }

    #[test]
    fn the_selected_value_is_the_one_reported() {
        // CLANCY_LOG wins, so a good RUST_LOG does not rescue a bad CLANCY_LOG.
        let (filter, warning) = read_warning(Some("clancy_gpu=trac"), Some("warn"));
        assert_eq!(filter, DEFAULT);
        assert!(warning.contains("clancy_gpu=trac"));
        // A bad RUST_LOG behind an unset CLANCY_LOG is reported too.
        let (_, warning) = read_warning(Some(" "), Some("clancy_gpu=trac"));
        assert!(warning.contains("clancy_gpu=trac"));
    }

    #[test]
    fn unset_empty_and_valid_values_do_not_warn() {
        for (clancy, rust) in [
            (None, None),
            (Some(""), None),
            (Some("  "), Some("")),
            (Some("info "), None),
            (None, Some("warn")),
        ] {
            let (_, warning) = read_warning(clancy, rust);
            assert!(warning.is_empty(), "{clancy:?}/{rust:?} warned: {warning}");
        }
    }

    #[test]
    fn the_warning_survives_a_broken_stderr() {
        struct Broken;
        impl Write for Broken {
            fn write(&mut self, _: &[u8]) -> std::io::Result<usize> {
                Err(std::io::ErrorKind::BrokenPipe.into())
            }
            fn flush(&mut self) -> std::io::Result<()> {
                Ok(())
            }
        }
        // Must not panic when stderr is closed.
        let f = filter_to(Some("clancy_gpu=trac".into()), None, &mut Broken);
        assert_eq!(f.to_string(), DEFAULT);
    }
}
