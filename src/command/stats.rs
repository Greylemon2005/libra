//! `libra stats` command for file-type statistics in the working tree.
//!
//! Walks the current working directory, counts regular files grouped by
//! extension, and prints a human-readable or JSON summary. Directories
//! `.libra/` and `target/` are always skipped.

use std::{collections::BTreeMap, fs, path::Path};

use clap::Parser;
use serde::Serialize;

use crate::{
    info_println,
    utils::{
        error::{CliError, CliResult},
        output::{OutputConfig, emit_json_data},
    },
};

const STATS_EXAMPLES: &str = "\
EXAMPLES:
    libra stats                  Count regular files in the working tree by extension
    libra stats --json           Structured JSON output for agents";

#[derive(Parser, Debug)]
#[command(after_help = STATS_EXAMPLES)]
pub struct StatsArgs {}

/// Grouped file counts returned by [`collect_stats`].
#[derive(Debug, Clone, Serialize)]
pub struct StatsOutput {
    /// Total number of regular files found.
    pub total_files: usize,
    /// Extension → count, sorted by extension name.
    /// Files without an extension are keyed as `"no_extension"`.
    pub by_extension: BTreeMap<String, usize>,
}

const NO_EXTENSION_KEY: &str = "no_extension";

/// Directories that are always excluded from the walk.
const IGNORED_DIRS: &[&str] = &[".libra", "target"];

/// Return `true` when the directory entry named `name` should be skipped.
///
/// Currently skips `.libra/` and `target/` at any depth.
pub fn should_ignore_dir(name: &str) -> bool {
    IGNORED_DIRS.contains(&name)
}

/// Walk `root` recursively, counting regular files grouped by extension.
///
/// Symbolic links, directories, and special files are silently skipped.
/// Files whose name lacks an extension (or starts with a dot and has no
/// *other* extension, e.g. `.gitignore`) are counted under
/// [`NO_EXTENSION_KEY`].
pub fn collect_stats(root: &Path) -> CliResult<StatsOutput> {
    let mut by_extension: BTreeMap<String, usize> = BTreeMap::new();
    let mut total_files: usize = 0;

    walk_dir(root, root, &mut by_extension, &mut total_files)
        .map_err(|error| CliError::fatal(format!("failed to collect stats: {error}")))?;

    Ok(StatsOutput {
        total_files,
        by_extension,
    })
}

fn walk_dir(
    base: &Path,
    dir: &Path,
    counts: &mut BTreeMap<String, usize>,
    total: &mut usize,
) -> Result<(), std::io::Error> {
    let entries = match fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(error) => {
            // Permission errors on a directory are warned and skipped.
            if error.kind() == std::io::ErrorKind::PermissionDenied {
                return Ok(());
            }
            return Err(error);
        }
    };

    for entry in entries {
        let entry = match entry {
            Ok(entry) => entry,
            Err(_) => continue,
        };

        let file_type = match entry.file_type() {
            Ok(ft) => ft,
            Err(_) => continue,
        };

        let entry_name = entry.file_name();
        let entry_name = entry_name.to_string_lossy();

        if file_type.is_dir() {
            if should_ignore_dir(&entry_name) {
                continue;
            }
            walk_dir(base, &entry.path(), counts, total)?;
        } else if file_type.is_file() {
            let ext = extension_key(&entry_name);
            *counts.entry(ext).or_insert(0) += 1;
            *total += 1;
        }
        // Symlinks and other special files are skipped.
    }

    Ok(())
}

/// Map a file name to its extension key for grouping.
///
/// Returns the lowercased extension (without the leading dot) for names
/// like `foo.rs` or `foo.tar.gz` (the last component after the final `.`).
/// Returns [`NO_EXTENSION_KEY`] when the name has no `.` or when the only
/// `.` is the first character (e.g. `.gitignore`, `.libraignore`).
fn extension_key(file_name: &str) -> String {
    // A leading dot with no other dot means "no extension" — `.gitignore`
    // should group under `no_extension`, not `gitignore`.
    if let Some(dot_pos) = file_name.rfind('.') {
        if dot_pos == 0 {
            return NO_EXTENSION_KEY.to_string();
        }
        return file_name[dot_pos + 1..].to_lowercase();
    }
    NO_EXTENSION_KEY.to_string()
}

/// CLI entry point that honours JSON / quiet / machine modes.
pub async fn execute_safe(_args: StatsArgs, output: &OutputConfig) -> CliResult<()> {
    let cwd = std::env::current_dir()
        .map_err(|error| CliError::fatal(format!("failed to get current directory: {error}")))?;

    let stats = collect_stats(&cwd)?;

    if output.is_json() {
        emit_json_data("stats", &stats, output)?;
    } else if !output.quiet {
        render_stats(&stats, output);
    }

    Ok(())
}

fn render_stats(stats: &StatsOutput, output: &OutputConfig) {
    info_println!(output, "Total files: {}", stats.total_files);
    if stats.by_extension.is_empty() {
        return;
    }
    // Determine column width for right-aligned counts.
    let max_count = stats.by_extension.values().max().copied().unwrap_or(0);
    let width = max_count.to_string().len().max(4);
    for (ext, count) in &stats.by_extension {
        info_println!(output, "  {ext:<12} {count:>width$}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extension_key_no_extension() {
        assert_eq!(extension_key("Makefile"), NO_EXTENSION_KEY);
        assert_eq!(extension_key("README"), NO_EXTENSION_KEY);
    }

    #[test]
    fn extension_key_dotfile_is_no_extension() {
        assert_eq!(extension_key(".gitignore"), NO_EXTENSION_KEY);
        assert_eq!(extension_key(".libraignore"), NO_EXTENSION_KEY);
    }

    #[test]
    fn extension_key_normal() {
        assert_eq!(extension_key("main.rs"), "rs");
        assert_eq!(extension_key("lib.rs"), "rs");
        assert_eq!(extension_key("Cargo.toml"), "toml");
    }

    #[test]
    fn extension_key_lowercases() {
        assert_eq!(extension_key("README.MD"), "md");
        assert_eq!(extension_key("image.PNG"), "png");
    }

    #[test]
    fn extension_key_double_extension() {
        // Last dot wins.
        assert_eq!(extension_key("archive.tar.gz"), "gz");
    }

    #[test]
    fn should_ignore_known_dirs() {
        assert!(should_ignore_dir(".libra"));
        assert!(should_ignore_dir("target"));
    }

    #[test]
    fn should_not_ignore_other_dirs() {
        assert!(!should_ignore_dir("src"));
        assert!(!should_ignore_dir("tests"));
        assert!(!should_ignore_dir("node_modules"));
    }

    #[test]
    fn collect_stats_in_temp_dir() {
        use std::fs;
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();

        // Create regular files with various extensions.
        fs::write(root.join("main.rs"), "fn main() {}").unwrap();
        fs::write(root.join("lib.rs"), "pub fn add() {}").unwrap();
        fs::write(root.join("Cargo.toml"), "[package]").unwrap();
        fs::write(root.join("README"), "hello").unwrap();
        fs::write(root.join(".gitignore"), "target/").unwrap();

        // Create ignored directories with files inside.
        fs::create_dir(root.join(".libra")).unwrap();
        fs::write(root.join(".libra").join("config"), "key=value").unwrap();

        fs::create_dir_all(root.join("target").join("debug")).unwrap();
        fs::write(root.join("target").join("debug").join("binary"), "elf").unwrap();

        // Create a normal subdirectory with files.
        fs::create_dir_all(root.join("src").join("sub")).unwrap();
        fs::write(root.join("src").join("sub").join("mod.rs"), "// mod").unwrap();

        let stats = collect_stats(root).unwrap();

        assert_eq!(stats.total_files, 6); // main.rs, lib.rs, Cargo.toml, README, .gitignore, src/sub/mod.rs

        // .libra/ and target/ contents are excluded.
        assert_eq!(stats.by_extension.get("rs").copied(), Some(3)); // main.rs, lib.rs, mod.rs
        assert_eq!(stats.by_extension.get("toml").copied(), Some(1));
        assert_eq!(
            stats.by_extension.get(NO_EXTENSION_KEY).copied(),
            Some(2) // README, .gitignore
        );

        // Ignored dirs must not appear at all.
        assert!(!stats.by_extension.contains_key("libra"));
        assert!(!stats.by_extension.contains_key(""));
    }

    #[test]
    fn collect_stats_empty_dir() {
        let tmp = tempfile::tempdir().unwrap();
        let stats = collect_stats(tmp.path()).unwrap();
        assert_eq!(stats.total_files, 0);
        assert!(stats.by_extension.is_empty());
    }

    #[test]
    fn parse_args_default() {
        let args = StatsArgs::parse_from(["stats"]);
        // StatsArgs is a unit struct; parsing succeeds trivially.
        let _ = args;
    }
}
