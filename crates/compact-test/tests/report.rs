//! The terminal reporter: colour as given, and a summary that counts what it listed.

mod support;

use compact_test::report::default::DefaultReporter;

fn render(fixture: &str, color: bool) -> (compact_test::RunReport, String) {
    let temp = tempfile::tempdir().unwrap();
    let options = support::options(fixture, temp.path());
    let mut reporter = DefaultReporter::new(Vec::new(), color);
    let report = compact_test::run(&options, &mut reporter).unwrap();
    reporter.summary(&report);
    let text = String::from_utf8(reporter.into_inner()).unwrap();
    (report, text)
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
