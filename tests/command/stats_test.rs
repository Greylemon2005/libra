//! Tests for the `libra stats` command.
//!
//! **Layer:** L1 — deterministic, no external dependencies.

use std::fs;

use super::*;

#[test]
fn stats_json_counts_files_by_extension_and_ignores_libra_and_target() {
    let tmp = tempdir().unwrap();
    let root = tmp.path();

    // Files that should be counted.
    fs::write(root.join("a.rs"), "// a").unwrap();
    fs::write(root.join("b.rs"), "// b").unwrap();
    fs::write(root.join("README"), "readme").unwrap();
    fs::write(root.join("note.md"), "# note").unwrap();

    // Files inside ignored directories — must NOT be counted.
    fs::create_dir(root.join("target")).unwrap();
    fs::write(root.join("target").join("ignored.rs"), "// ignored").unwrap();

    fs::create_dir(root.join(".libra")).unwrap();
    fs::write(root.join(".libra").join("ignored.toml"), "ignored = true").unwrap();

    let output = run_libra_command(&["stats", "--json"], root);
    assert_cli_success(&output, "stats --json should succeed");

    let json = parse_json_stdout(&output);
    assert_eq!(json["command"], "stats");
    assert_eq!(json["data"]["total_files"], 4);
    assert_eq!(json["data"]["by_extension"]["rs"], 2);
    assert_eq!(json["data"]["by_extension"]["md"], 1);
    assert_eq!(json["data"]["by_extension"]["no_extension"], 1);

    // Ignored directories must not appear.
    assert!(
        !json["data"]["by_extension"]
            .as_object()
            .unwrap()
            .contains_key("toml")
    );
}
