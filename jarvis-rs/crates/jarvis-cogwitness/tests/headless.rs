//! The headless core must not depend on any desktop crate. This reads the
//! activated dependency graph (`cargo tree`, normal and build edges, every
//! feature of this crate on), not just the manifest, so a transitive desktop
//! dependency would also turn it red.

use std::process::Command;

const FORBIDDEN: [&str; 10] = [
    "wgpu",
    "wry",
    "winit",
    "glyphon",
    "cpal",
    "tao",
    "gtk",
    "webkit2gtk",
    "portable-pty",
    "reqwest",
];

#[test]
fn the_witness_resolves_no_desktop_gpu_audio_or_network_crate() {
    let cargo = std::env::var("CARGO").unwrap_or_else(|_| "cargo".into());
    let out = Command::new(cargo)
        .args([
            "tree",
            "--offline",
            "--all-features",
            "--edges",
            "normal,build",
            "--prefix",
            "none",
            "--format",
            "{p}",
            "--manifest-path",
            concat!(env!("CARGO_MANIFEST_DIR"), "/Cargo.toml"),
        ])
        .output()
        .expect("run cargo tree");
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let tree = String::from_utf8(out.stdout).unwrap();
    // One package per line: `<name> v<version> [(<source>)] [(*)]`.
    let mut names: Vec<&str> = tree
        .lines()
        .filter_map(|l| l.split_whitespace().next())
        .collect();
    names.sort_unstable();
    names.dedup();
    assert!(
        names.contains(&"lance-graph-flow"),
        "anti-vacuity: the graph was read"
    );
    for f in FORBIDDEN {
        assert!(!names.contains(&f), "headless core resolves {f}");
    }
    assert!(
        !names
            .iter()
            .any(|n| n.starts_with("jarvis-") && *n != "jarvis-cogwitness"),
        "the witness depends on no desktop jarvis-* crate"
    );
}
