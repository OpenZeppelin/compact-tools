//! The terminal reporter: colour as given, and a summary that counts what it listed.

mod support;

use compact_test::report::default::DefaultReporter;

fn render(fixture: &str, color: bool) -> (compact_test::RunReport, String) {
    render_with(fixture, color, None)
}

fn render_with(
    fixture: &str,
    color: bool,
    pattern: Option<&str>,
) -> (compact_test::RunReport, String) {
    let temp = tempfile::tempdir().unwrap();
    let mut options = support::options(fixture, temp.path());
    options.test_name_pattern = pattern.map(str::to_owned);
    render_options(&options, color)
}

fn render_options(
    options: &compact_test::RunOptions,
    color: bool,
) -> (compact_test::RunReport, String) {
    let mut reporter = DefaultReporter::new(Vec::new(), color);
    let report = compact_test::run(options, &mut reporter).unwrap();
    reporter.summary(&report);
    let text = String::from_utf8(reporter.into_inner()).unwrap();
    (report, text)
}

/// The `❯` frame lines of the report.
fn frame_lines(text: &str) -> Vec<&str> {
    text.lines()
        .filter(|line| line.starts_with(" \u{276f} "))
        .collect()
}

#[test]
fn the_frames_down_to_the_first_project_frame_are_printed() {
    let temp = tempfile::tempdir().unwrap();
    let mut options = support::options("builtin-frames", temp.path());
    options.builtins = vec![(
        "lib-under-test".to_owned(),
        "export function boom() {\n  throw new Error('boom');\n}\n".into(),
    )];
    let (_, text) = render_options(&options, false);
    assert_eq!(
        frame_lines(&text),
        [
            " \u{276f} boom (engine:lib-under-test:2:9)",
            " \u{276f} thrower.test.ts:5:3"
        ],
        "{text}"
    );
    let (_, text) = render("engine-frames", false);
    assert_eq!(
        frame_lines(&text),
        [" \u{276f} decode (helper.test.ts:4:17)"],
        "{text}"
    );
}

#[test]
fn colour_follows_the_given_setting() {
    let (_, plain) = render("basic", false);
    assert!(!plain.contains('\u{1b}'), "{plain}");
    let (_, coloured) = render("basic", true);
    assert!(coloured.contains('\u{1b}'), "{coloured}");
}

#[test]
fn the_summary_counts_the_listed_statuses() {
    let (report, text) = render("parallel", false);
    let counts = report.counts();
    let listed = |status: &str| {
        text.lines()
            .filter(|line| line.starts_with(' ') && line.trim_start().starts_with(status))
            .count()
    };
    let tests_line = text
        .lines()
        .find(|line| line.trim_start().starts_with("Tests "))
        .unwrap();
    for (count, word) in [
        (counts.failed, "failed"),
        (counts.passed, "passed"),
        (counts.skipped, "skipped"),
        (counts.todo, "todo"),
    ] {
        if count > 0 {
            assert!(
                tests_line.contains(&format!("{count} {word}")),
                "{tests_line}"
            );
        }
    }
    assert!(
        tests_line.ends_with(&format!("({})", counts.total())),
        "{tests_line}"
    );
    assert_eq!(listed("\u{2713}"), counts.passed, "{text}");
}

/// The summary's `Test Files` and `Tests` lines.
fn summary_lines(text: &str) -> Vec<&str> {
    text.lines()
        .filter(|line| line.starts_with(" Test Files") || line.starts_with("      Tests"))
        .collect()
}

#[test]
fn a_file_where_no_test_ran_is_counted_skipped() {
    let (_, text) = render("skipped-files", false);
    assert_eq!(
        summary_lines(&text),
        [
            " Test Files  1 passed | 3 skipped (4)",
            "      Tests  1 passed | 3 skipped | 2 todo (6)",
        ]
    );
    let (_, text) = render_with("basic", false, Some("no such test"));
    assert_eq!(
        summary_lines(&text),
        [" Test Files  2 skipped (2)", "      Tests  5 skipped (5)"]
    );
}
