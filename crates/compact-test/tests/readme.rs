//! The README's quick start and CLI help match the binary.

mod support;

const README: &str = include_str!("../README.md");

/// The fenced blocks of the README section headed `heading`, as `(language, body)`.
fn blocks(heading: &str) -> Vec<(&'static str, String)> {
    let start = README
        .find(&format!("\n## {heading}\n"))
        .unwrap_or_else(|| panic!("no section {heading}"));
    let section = &README[start + 1..];
    let section = section.find("\n## ").map_or(section, |end| &section[..end]);
    let mut found = Vec::new();
    let mut lines = section.lines();
    while let Some(line) = lines.next() {
        let Some(language) = line.strip_prefix("```") else {
            continue;
        };
        let body: Vec<&str> = lines.by_ref().take_while(|l| *l != "```").collect();
        found.push((language, body.join("\n")));
    }
    found
}

fn block(heading: &str, index: usize, language: &str) -> String {
    let (found, body) = blocks(heading)
        .into_iter()
        .nth(index)
        .unwrap_or_else(|| panic!("{heading} has no block {index}"));
    assert_eq!(found, language, "{heading} block {index}");
    body
}

/// Output with what changes between runs masked: the version, durations and the clock.
fn mask(text: &str) -> String {
    text.trim_matches('\n')
        .lines()
        .map(|line| {
            let trimmed = line.trim_start();
            if trimmed.starts_with("Start at") {
                return "   Start at  <clock>".to_owned();
            }
            if trimmed.starts_with("Duration") {
                return "   Duration  <time>".to_owned();
            }
            if let Some((badge, rest)) = line.split_once(" RUN  compact-test ") {
                let path = rest.split_once("  ").map_or("", |(_, path)| path);
                return format!("{badge} RUN  compact-test <version>  {path}");
            }
            match line.rsplit_once(' ') {
                Some((head, last))
                    if last.ends_with("ms")
                        && last.len() > 2
                        && last[..last.len() - 2].bytes().all(|b| b.is_ascii_digit()) =>
                {
                    format!("{head} <ms>")
                }
                _ => line.to_owned(),
            }
        })
        .collect::<Vec<_>>()
        .join("\n")
}

#[test]
fn the_quick_start_spec_is_the_committed_fixture() {
    let fixture = support::fixture("readme").join("test/add.test.ts");
    let committed = std::fs::read_to_string(fixture).unwrap();
    assert_eq!(block("Quick start", 0, "ts"), committed.trim_end());
    assert_eq!(block("Quick start", 1, "sh"), "compact-test");
}

#[test]
fn the_quick_start_output_is_what_the_binary_prints() {
    let root = support::fixture("readme");
    let output = support::bare_binary(&root).assert().success();
    let stdout = String::from_utf8(output.get_output().stdout.clone()).unwrap();
    let canonical = std::fs::canonicalize(&root).unwrap();
    let stdout = stdout.replace(&canonical.display().to_string(), "/path/to/project");
    assert_eq!(mask(&stdout), mask(&block("Quick start", 2, "text")));
}

#[test]
fn the_cli_block_is_the_short_help() {
    let output = support::bare_binary(&support::fixture("readme"))
        .arg("-h")
        .assert()
        .success();
    let help = String::from_utf8(output.get_output().stdout.clone()).unwrap();
    assert_eq!(block("CLI", 0, "text"), help.trim_end());
}
