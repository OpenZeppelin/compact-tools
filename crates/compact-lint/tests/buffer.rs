//! `compact_lint::buffer` against the CLI paths it shares: `check`, `fix` and the walk.

use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};

use compact_lint::buffer::{self, LoadedConfig, Replacement, Session};
use compact_lint::check;
use compact_lint::diagnostic::Level;
use compact_lint::report::RuleId;
use compact_lint::target;
use compact_lint::timing::Timings;
use walkdir::WalkDir;

/// The value an inserted constraints annotation carries.
const UNMEASURED: &str = "k=?, rows=?";

fn fixtures() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures")
        .canonicalize()
        .expect("the fixtures exist")
}

fn loaded(root: &Path) -> LoadedConfig {
    buffer::load(&root.join("compact.toml"))
        .expect("the config loads")
        .expect("the config has a [lint] table")
}

fn read(path: &Path) -> String {
    std::fs::read_to_string(path).expect("the source is readable")
}

/// Every `.compact` file under `root`, sorted.
fn compact_files(root: &Path) -> Vec<PathBuf> {
    let mut files: Vec<PathBuf> = WalkDir::new(root)
        .into_iter()
        .map(|entry| entry.expect("the tree is walkable").into_path())
        .filter(|path| {
            path.extension()
                .is_some_and(|extension| extension == "compact")
        })
        .collect();
    files.sort();
    files
}

/// `source` with the replacements spliced in, highest offset first.
fn spliced(source: &str, replacements: &[Replacement]) -> String {
    let mut out = source.to_owned();
    for replacement in replacements.iter().rev() {
        out.replace_range(replacement.range.clone(), &replacement.text);
    }
    out
}

fn assert_sorted_and_disjoint(replacements: &[Replacement], context: &str) {
    for pair in replacements.windows(2) {
        assert!(
            pair[0].range.end <= pair[1].range.start,
            "{context}: {:?} overlaps or precedes {:?}",
            pair[0].range,
            pair[1].range
        );
    }
}

/// The comparable fields of a diagnostic: rule, level, span, message, advice, fix title.
type Row = (RuleId, Level, String, String, Vec<String>, Option<String>);

/// `check::run` reads each file by its path relative to `cwd`, so the process must be there.
static WORKING_DIRECTORY: Mutex<()> = Mutex::new(());

fn check_in(root: &Path) -> check::Outcome {
    let options = check::Options {
        paths: Vec::new(),
        config_path: None,
        strict: false,
        no_format: true,
        compact_bin: "compact".into(),
    };
    let _guard = WORKING_DIRECTORY
        .lock()
        .unwrap_or_else(PoisonError::into_inner);
    let previous = std::env::current_dir().expect("a working directory");
    std::env::set_current_dir(root).expect("the case is a directory");
    let outcome = check::run(&options, root, &mut Timings::default());
    std::env::set_current_dir(previous).expect("the working directory is restored");
    outcome.expect("check runs on the case")
}

fn assert_findings_match_check(name: &str) {
    let root = fixtures().join(name);
    let outcome = check_in(&root);
    let config = loaded(&root);
    let mut session = Session::new().expect("the bundled grammar loads");

    let selected: Vec<PathBuf> = compact_files(&root)
        .into_iter()
        .filter(|file| config.selects(file))
        .collect();
    assert_eq!(
        selected.len(),
        outcome.files_checked,
        "files in case {name}"
    );

    let expected: Vec<Row> = outcome
        .diagnostics
        .iter()
        .map(|diagnostic| {
            (
                diagnostic.rule,
                diagnostic.level,
                format!("{:?}", diagnostic.span.expect("a positioned diagnostic")),
                diagnostic.message.clone(),
                diagnostic.advice.clone(),
                diagnostic.fix.as_ref().map(|preview| preview.title.clone()),
            )
        })
        .collect();

    let mut actual: Vec<Row> = Vec::new();
    for file in &selected {
        let display = file.strip_prefix(&root).expect("the file is in the case");
        for finding in session
            .findings(display, &read(file), &config)
            .expect("the buffer lints")
        {
            if let Some(fix) = &finding.fix {
                assert_sorted_and_disjoint(&fix.replacements, name);
            }
            actual.push((
                finding.rule,
                finding.level,
                format!("{:?}", finding.span),
                finding.message,
                vec![finding.advice],
                finding.fix.map(|fix| fix.title),
            ));
        }
    }

    assert!(!expected.is_empty(), "case {name} reports something");
    assert_eq!(actual, expected, "findings for case {name}");
}

#[test]
fn findings_equal_check_on_missing_doc() {
    assert_findings_match_check("missing-doc");
}

#[test]
fn findings_equal_check_on_fix_skeleton() {
    assert_findings_match_check("fix-skeleton");
}

#[test]
fn findings_equal_check_on_exclude_explicit_dir() {
    assert_findings_match_check("exclude-explicit-dir");
}

#[test]
fn an_overrun_comment_is_a_parse_finding() {
    let root = fixtures().join("parse-comment-overrun");
    let findings = Session::new()
        .expect("the bundled grammar loads")
        .findings(
            Path::new("Overrun.compact"),
            &read(&root.join("Overrun.compact")),
            &loaded(&root),
        )
        .expect("the buffer lints");

    assert_eq!(findings.len(), 1, "{findings:?}");
    assert_eq!(findings[0].rule, RuleId::PARSE);
    assert_eq!(findings[0].span.start.line, 3);
    assert_eq!(findings[0].span.start.column, 8);
    assert!(!findings[0].syntax_error);
    assert!(findings[0].fix.is_none());
}

#[test]
fn an_error_node_is_a_syntax_error_parse_finding() {
    let root = fixtures().join("parse");
    let findings = Session::new()
        .expect("the bundled grammar loads")
        .findings(
            Path::new("Broken.compact"),
            &read(&root.join("Broken.compact")),
            &loaded(&root),
        )
        .expect("the buffer lints");

    assert_eq!(findings.len(), 1, "{findings:?}");
    assert_eq!(findings[0].rule, RuleId::PARSE);
    assert!(findings[0].syntax_error);
}

#[test]
fn findings_without_fixes_equal_findings_but_for_the_fix() {
    let mut session = Session::new().expect("the bundled grammar loads");
    let mut fixable = 0;
    for name in [
        "missing-doc",
        "fix-skeleton",
        "forbidden-tag",
        "parse",
        "parse-comment-overrun",
    ] {
        let root = fixtures().join(name);
        let config = loaded(&root);
        for file in compact_files(&root) {
            let display = file.strip_prefix(&root).expect("the file is in the case");
            let source = read(&file);
            let full = session
                .findings(display, &source, &config)
                .expect("the buffer lints");
            let cheap = session
                .findings_without_fixes(display, &source, &config)
                .expect("the buffer lints");

            fixable += full.iter().filter(|finding| finding.fix.is_some()).count();
            assert!(cheap.iter().all(|finding| finding.fix.is_none()));
            let unfixed: Vec<_> = full
                .into_iter()
                .map(|finding| buffer::Finding {
                    fix: None,
                    ..finding
                })
                .collect();
            assert_eq!(cheap, unfixed, "{}", file.display());
        }
    }
    assert!(fixable > 0, "some case offers a fix");
}

/// Every `fix-*` case with a committed `before/` and `after/` tree.
fn fix_cases() -> Vec<PathBuf> {
    let mut cases: Vec<PathBuf> = std::fs::read_dir(fixtures())
        .expect("the fixtures are readable")
        .map(|entry| entry.expect("the entry is readable").path())
        .filter(|path| {
            path.file_name()
                .is_some_and(|name| name.to_string_lossy().starts_with("fix-"))
                && path.join("after").is_dir()
        })
        .collect();
    cases.sort();
    assert!(!cases.is_empty());
    cases
}

#[test]
fn fix_all_with_placeholders_writes_what_compact_lint_fix_writes() {
    let mut session = Session::new().expect("the bundled grammar loads");
    for case in fix_cases() {
        let config = loaded(&case);
        let before = case.join("before");
        for file in compact_files(&before) {
            let relative = file.strip_prefix(&before).expect("the file is in before/");
            let source = read(&file);
            let replacements = session
                .fix_all(relative, &source, &config, false)
                .expect("the buffer fixes");

            let context = format!("{}", case.join(relative).display());
            assert_sorted_and_disjoint(&replacements, &context);
            assert_eq!(
                spliced(&source, &replacements),
                read(&case.join("after").join(relative)),
                "{context}"
            );
        }
    }
}

#[test]
fn fix_all_safe_only_never_inserts_a_placeholder() {
    let mut session = Session::new().expect("the bundled grammar loads");
    let mut applied = 0;
    for case in fix_cases() {
        let config = loaded(&case);
        let placeholder = config.config.fix.placeholder.clone();
        let before = case.join("before");
        for file in compact_files(&before) {
            let relative = file.strip_prefix(&before).expect("the file is in before/");
            let source = read(&file);
            let replacements = session
                .fix_all(relative, &source, &config, true)
                .expect("the buffer fixes");
            applied += replacements.len();

            let fixed = spliced(&source, &replacements);
            for marker in [placeholder.as_str(), UNMEASURED] {
                assert_eq!(
                    fixed.matches(marker).count(),
                    source.matches(marker).count(),
                    "{marker} in {}",
                    case.join(relative).display()
                );
            }
        }
    }
    assert!(applied > 0, "some case takes a safe fix");
}

/// The findings for `before/<file>` of fix case `case`, with the source.
fn before_findings(case: &str, file: &str) -> (String, LoadedConfig, Vec<buffer::Finding>) {
    let root = fixtures().join(case);
    let config = loaded(&root);
    let source = read(&root.join("before").join(file));
    let findings = Session::new()
        .expect("the bundled grammar loads")
        .findings(Path::new(file), &source, &config)
        .expect("the buffer lints");
    (source, config, findings)
}

fn finding_on(findings: &[buffer::Finding], rule: RuleId, line: usize) -> &buffer::Finding {
    findings
        .iter()
        .find(|finding| finding.rule == rule && finding.span.start.line == line)
        .unwrap_or_else(|| panic!("a {rule} finding on line {line}: {findings:#?}"))
}

#[test]
fn a_missing_constraints_tag_quick_fix_writes_the_constraints_line() {
    let (source, config, findings) = before_findings("fix-constraints-once", "Once.compact");
    let tag = finding_on(&findings, RuleId::MISSING_TAG, 12);
    let constraints = finding_on(&findings, RuleId::MISSING_CONSTRAINTS, 12);
    assert_eq!(tag.fix, constraints.fix);

    let fix = tag.fix.as_ref().expect("the missing tag has a fix");
    let fixed = spliced(&source, &fix.replacements);
    let after = Session::new()
        .expect("the bundled grammar loads")
        .findings(Path::new("Once.compact"), &fixed, &config)
        .expect("the fixed buffer lints");
    assert!(
        after
            .iter()
            .all(|finding| finding.rule != RuleId::CONSTRAINTS_FORMAT),
        "{after:#?}"
    );
}

#[test]
fn an_undocumented_circuit_constraints_quick_fix_writes_the_skeleton() {
    let (_, _, findings) = before_findings("fix-skeleton", "Bare.compact");

    assert_eq!(
        finding_on(&findings, RuleId::MISSING_CONSTRAINTS, 29).fix,
        finding_on(&findings, RuleId::MISSING_DOC, 29).fix
    );
}

#[test]
fn load_is_none_without_a_lint_table() {
    let path = fixtures().join("no-lint-table/compact.toml");

    assert!(buffer::load(&path).expect("the config reads").is_none());
}

#[test]
fn an_excluded_file_is_not_selected() {
    let root = fixtures().join("exclude-explicit-dir");
    let config = loaded(&root);

    assert!(config.selects(&root.join("contracts/live/Live.compact")));
    assert!(!config.selects(&root.join("contracts/archive/Old.compact")));
}

#[test]
fn fragments_and_generated_mocks_are_not_selected_and_the_walk_agrees() {
    let directory = tempfile::TempDir::new().expect("a temporary directory");
    let root = directory
        .path()
        .canonicalize()
        .expect("the directory resolves");
    let module = "pragma language_version >= 0.28.0;\nmodule A {\n}\n";
    for (path, text) in [
        (
            "compact.toml",
            "[lint]\n\n[mock]\ntest_dir = \"{dir}/spec\"\n\n[[mock.rules]]\nmodules = [\"a/*\"]\n",
        ),
        ("src/a/A.compact", module),
        ("src/a/spec/artifacts/MockA.compact", module),
        ("src/a/spec/MockA.fragment.compact", module),
        ("src/a/test/artifacts/Kept.compact", module),
        ("node_modules/dep/Dep.compact", module),
        ("src/a/notes.txt", module),
    ] {
        let target = root.join(path);
        std::fs::create_dir_all(target.parent().expect("a parent")).expect("dirs");
        std::fs::write(target, text).expect("written");
    }
    let config = loaded(&root);

    assert!(config.selects(&root.join("src/a/A.compact")));
    assert!(!config.selects(&root.join("src/a/spec/artifacts/MockA.compact")));
    assert!(!config.selects(&root.join("src/a/spec/MockA.fragment.compact")));
    assert!(!config.selects(&root.join("node_modules/dep/Dep.compact")));
    assert!(!config.selects(&root.join("src/a/notes.txt")));

    let walked = target::resolve(&[], None, &root).expect("the walk resolves");
    let walked: Vec<PathBuf> = walked.files.iter().map(|file| root.join(file)).collect();
    let selected: Vec<PathBuf> = compact_files(&root)
        .into_iter()
        .filter(|file| config.selects(file))
        .collect();
    assert_eq!(selected, walked);
}

/// Writes each `(path, text)` under `root`, creating directories.
fn write_tree(root: &Path, files: &[(&str, &str)]) {
    for (path, text) in files {
        let target = root.join(path);
        std::fs::create_dir_all(target.parent().expect("a parent")).expect("dirs");
        std::fs::write(target, text).expect("written");
    }
}

#[cfg(unix)]
#[test]
fn a_path_through_a_symlink_is_not_selected_and_the_walk_agrees() {
    let directory = tempfile::TempDir::new().expect("a temporary directory");
    let root = directory
        .path()
        .canonicalize()
        .expect("the directory resolves");
    let module = "pragma language_version >= 0.28.0;\nmodule A {\n}\n";
    write_tree(
        &root,
        &[
            ("compact.toml", "[lint]\n"),
            ("src/A.compact", module),
            ("vendor/shared/Lib.compact", module),
        ],
    );
    std::os::unix::fs::symlink("../vendor/shared", root.join("src/shared")).expect("dir link");
    std::os::unix::fs::symlink("A.compact", root.join("src/Link.compact")).expect("file link");
    let config = loaded(&root);

    assert!(config.selects(&root.join("src/A.compact")));
    assert!(config.selects(&root.join("vendor/shared/Lib.compact")));
    assert!(!config.selects(&root.join("src/shared/Lib.compact")));
    assert!(!config.selects(&root.join("src/Link.compact")));

    let walked = target::resolve(&[], None, &root).expect("the walk resolves");
    let walked: Vec<PathBuf> = walked.files.iter().map(|file| root.join(file)).collect();
    let selected: Vec<PathBuf> = [
        "src/A.compact",
        "src/Link.compact",
        "src/shared/Lib.compact",
        "vendor/shared/Lib.compact",
    ]
    .iter()
    .map(|path| root.join(path))
    .filter(|file| config.selects(file))
    .collect();
    assert_eq!(selected, walked);
}

#[test]
fn a_relative_config_path_selects_only_below_its_directory() {
    let directory = tempfile::TempDir::new().expect("a temporary directory");
    let root = directory
        .path()
        .canonicalize()
        .expect("the directory resolves");
    write_tree(&root, &[("compact.toml", "[lint]\n")]);

    let _guard = WORKING_DIRECTORY
        .lock()
        .unwrap_or_else(PoisonError::into_inner);
    let previous = std::env::current_dir().expect("a working directory");
    std::env::set_current_dir(&root).expect("the case is a directory");
    let config = loaded(Path::new(""));
    let selects = ["/etc/x.compact", "../elsewhere/J.compact", "src/A.compact"]
        .map(|path| config.selects(Path::new(path)));
    let absolute = config.selects(&root.join("src/A.compact"));
    std::env::set_current_dir(previous).expect("the working directory is restored");

    assert_eq!(selects, [false, false, true]);
    assert!(absolute);
}

#[test]
fn findings_fixing_computes_only_the_picked_fixes() {
    let (source, config, all) = before_findings("fix-skeleton", "Bare.compact");
    let picked = finding_on(&all, RuleId::MISSING_DOC, 29);
    assert!(picked.fix.is_some(), "{picked:#?}");

    let some = Session::new()
        .expect("the bundled grammar loads")
        .findings_fixing(Path::new("Bare.compact"), &source, &config, |finding| {
            finding.rule == picked.rule && finding.span == picked.span
        })
        .expect("the buffer lints");

    assert_eq!(some.len(), all.len());
    for (some, all) in some.iter().zip(&all) {
        let expected = if some.rule == picked.rule && some.span == picked.span {
            all.fix.clone()
        } else {
            None
        };
        assert_eq!(some.fix, expected, "{some:#?}");
        assert_eq!((some.rule, some.span), (all.rule, all.span));
    }
}
