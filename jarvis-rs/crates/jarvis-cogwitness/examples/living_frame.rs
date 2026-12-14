//! Run the J0/J1 replay once and write a read-only Living Frame plugin:
//!
//! ```text
//! cargo +1.100.1 run --manifest-path jarvis-rs/crates/jarvis-cogwitness/Cargo.toml \
//!     --features report --example living_frame -- --out <dir>
//! ```
//!
//! `<dir>` receives `plugin.toml`, `index.html`, `portal.css` and `report.js`. Copy it to
//! `~/.config/jarvis/plugins/living-frame/` to open it from the palette. The
//! example never writes outside `--out`, and refuses to run without it.

use std::path::PathBuf;

use jarvis_cogwitness::fixture::run_replay;
use jarvis_cogwitness::report::Report;

const PLUGIN_TOML: &str = include_str!("../plugin/living-frame/plugin.toml");
const INDEX_HTML: &str = include_str!("../plugin/living-frame/index.html");
/// The report-rs cockpit shell and a2ui dark theme, copied as static CSS.
const PORTAL_CSS: &str = include_str!("../plugin/living-frame/portal.css");

/// The resolved lance-graph git revision, read from this workspace's
/// (uncommitted) Cargo.lock.
fn lance_graph_rev() -> String {
    let lock = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/Cargo.lock"))
        .unwrap_or_default();
    lock.lines()
        .find_map(|l| {
            l.trim()
                .strip_prefix(
                    "source = \"git+https://github.com/AdaWorldAPI/lance-graph?branch=main#",
                )
                .map(|r| r.trim_end_matches('"').to_string())
        })
        .unwrap_or_else(|| "unknown".into())
}

fn main() {
    let mut args = std::env::args().skip(1);
    let out = match (args.next().as_deref(), args.next()) {
        (Some("--out"), Some(dir)) => PathBuf::from(dir),
        _ => {
            eprintln!("usage: living_frame --out <dir>");
            std::process::exit(2);
        }
    };
    let replay = run_replay();
    let report = Report::from_replay(&replay, lance_graph_rev());
    std::fs::create_dir_all(&out).expect("create --out");
    std::fs::write(out.join("plugin.toml"), PLUGIN_TOML).expect("write plugin.toml");
    std::fs::write(out.join("index.html"), INDEX_HTML).expect("write index.html");
    std::fs::write(out.join("portal.css"), PORTAL_CSS).expect("write portal.css");
    std::fs::write(
        out.join("report.js"),
        format!("window.JARVIS0_REPORT = {};\n", report.to_json()),
    )
    .expect("write report.js");
    println!("{}", report.to_json());
}
