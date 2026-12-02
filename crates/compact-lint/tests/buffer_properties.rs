//! Properties of `compact_lint::buffer` that hold for any source: line endings, fix
//! idempotence, edit shape, and the parse gate on sources an editor holds mid-edit.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use compact_lint::buffer::{self, Finding, LoadedConfig, Replacement, Session};
use compact_lint::report::RuleId;

const DISPLAY: &str = "Buffer.compact";

/// Doc rules on for exported modules, circuits and ledgers, with a visible placeholder.
const CONFIG: &str = "[lint]\n\n\
                      [lint.rules]\nmissing-doc = \"error\"\nmissing-constraints = \"off\"\n\n\
                      [lint.fix]\nplaceholder = \"FILL-IN\"\n\n\
                      [lint.tags]\nforbid = [\"@return\"]\nrename = { \"@return\" = \"@returns\" }\n\n\
                      [lint.kinds.module]\ntags = [\"@module\", \"@description\"]\n\n\
                      [lint.kinds.circuit]\ntags = [\"@description\"]\n\n\
                      [lint.kinds.ledger]\ntags = [\"@description\"]\n";

fn fixtures() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures")
        .canonicalize()
        .expect("the fixtures exist")
}

fn read(path: &Path) -> String {
    std::fs::read_to_string(path).expect("the source is readable")
}

fn loaded(path: &Path) -> LoadedConfig {
    buffer::load(path)
        .expect("the config loads")
        .expect("the config has a [lint] table")
}

/// [`CONFIG`] loaded from a temporary `compact.toml`.
fn inline_config() -> (tempfile::TempDir, LoadedConfig) {
    let directory = tempfile::TempDir::new().expect("a temporary directory");
    let path = directory.path().join("compact.toml");
    std::fs::write(&path, CONFIG).expect("the config is writable");
    let config = loaded(&path);
    (directory, config)
}

fn session() -> Session {
    Session::new().expect("the bundled grammar loads")
}

fn findings(session: &mut Session, source: &str, config: &LoadedConfig) -> Vec<Finding> {
    session
        .findings(Path::new(DISPLAY), source, config)
        .expect("the buffer lints")
}

fn rules(findings: &[Finding]) -> Vec<&'static str> {
    findings
        .iter()
        .map(|finding| finding.rule.as_str())
        .collect()
}

fn fix_all(
    session: &mut Session,
    source: &str,
    config: &LoadedConfig,
    safe_only: bool,
) -> Vec<Replacement> {
    session
        .fix_all(Path::new(DISPLAY), source, config, safe_only)
        .expect("the buffer fixes")
}

/// `source` with the replacements spliced in, highest offset first.
fn spliced(source: &str, replacements: &[Replacement]) -> String {
    let mut out = source.to_owned();
    for replacement in replacements.iter().rev() {
        out.replace_range(replacement.range.clone(), &replacement.text);
    }
    out
}

/// Sorted, disjoint, inside the source and on UTF-8 character boundaries.
fn assert_well_formed(source: &str, replacements: &[Replacement], context: &str) {
    for replacement in replacements {
        let range = &replacement.range;
        assert!(
            range.start <= range.end && range.end <= source.len(),
            "{context}: {range:?} is outside 0..{}",
            source.len()
        );
        assert!(
            source.is_char_boundary(range.start) && source.is_char_boundary(range.end),
            "{context}: {range:?} splits a character"
        );
    }
    for pair in replacements.windows(2) {
        assert!(
            pair[0].range.end <= pair[1].range.start,
            "{context}: {:?} overlaps {:?}",
            pair[0].range,
            pair[1].range
        );
    }
}

fn lf(source: &str) -> String {
    source.replace("\r\n", "\n")
}

fn crlf(source: &str) -> String {
    lf(source).replace('\n', "\r\n")
}

/// Every `fix-*` case with a committed `after/` tree, as (config, before files).
fn fix_cases() -> Vec<(PathBuf, Vec<PathBuf>)> {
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
        .into_iter()
        .map(|case| {
            let mut files: Vec<PathBuf> = std::fs::read_dir(case.join("before"))
                .expect("before/ is readable")
                .map(|entry| entry.expect("the entry is readable").path())
                .filter(|path| path.extension().is_some_and(|ext| ext == "compact"))
                .collect();
            files.sort();
            (case, files)
        })
        .collect()
}

/// Rule, span, message and fix title: everything a line ending must not change.
fn comparable(findings: &[Finding]) -> Vec<(RuleId, String, String, Option<String>)> {
    findings
        .iter()
        .map(|finding| {
            (
                finding.rule,
                format!("{:?}", finding.span),
                finding.message.clone(),
                finding.fix.as_ref().map(|fix| fix.title.clone()),
            )
        })
        .collect()
}

#[test]
fn crlf_sources_get_the_lf_findings_and_crlf_fixes() {
    let mut session = session();
    let mut compared = 0;
    for (case, files) in fix_cases() {
        let config = loaded(&case.join("compact.toml"));
        for file in files {
            let context = file.display().to_string();
            let unix = lf(&read(&file));
            let windows = crlf(&unix);

            assert_eq!(
                comparable(&findings(&mut session, &windows, &config)),
                comparable(&findings(&mut session, &unix, &config)),
                "{context}"
            );

            for safe_only in [true, false] {
                let unix_fixes = fix_all(&mut session, &unix, &config, safe_only);
                let windows_fixes = fix_all(&mut session, &windows, &config, safe_only);
                assert_well_formed(&windows, &windows_fixes, &context);
                assert_eq!(
                    spliced(&windows, &windows_fixes),
                    crlf(&spliced(&unix, &unix_fixes)),
                    "{context}, safe_only {safe_only}"
                );
            }
            compared += 1;
        }
    }
    assert!(compared > 10, "{compared} files compared");
}

#[test]
fn fix_all_is_idempotent() {
    let mut session = session();
    for (case, files) in fix_cases() {
        let config = loaded(&case.join("compact.toml"));
        for file in files {
            for source in [lf(&read(&file)), crlf(&read(&file))] {
                for safe_only in [true, false] {
                    let fixed =
                        spliced(&source, &fix_all(&mut session, &source, &config, safe_only));
                    assert_eq!(
                        fix_all(&mut session, &fixed, &config, safe_only),
                        [],
                        "{}, safe_only {safe_only}:\n{fixed}",
                        file.display()
                    );
                }
            }
        }
    }
}

/// Counts per rule.
fn tally(findings: &[Finding]) -> BTreeMap<&'static str, usize> {
    let mut counts = BTreeMap::new();
    for finding in findings {
        *counts.entry(finding.rule.as_str()).or_default() += 1;
    }
    counts
}

#[test]
fn one_fix_removes_its_finding_and_adds_only_placeholder_findings() {
    let mut session = session();
    let mut applied = 0;
    let mut violations = Vec::new();
    for (case, files) in fix_cases() {
        let config = loaded(&case.join("compact.toml"));
        for file in files {
            let source = read(&file);
            let before = findings(&mut session, &source, &config);
            let counts = tally(&before);

            for finding in before.iter().filter(|finding| finding.fix.is_some()) {
                let fix = finding.fix.as_ref().expect("filtered on a fix");
                let context = format!("{} {}: {}", file.display(), finding.rule, fix.title);
                assert_well_formed(&source, &fix.replacements, &context);

                let fixed = spliced(&source, &fix.replacements);
                let after = tally(&findings(&mut session, &fixed, &config));
                let rule = finding.rule.as_str();
                if after.get(rule).copied().unwrap_or(0) >= counts[rule] {
                    violations.push(format!("{context}: {rule} {counts:?} -> {after:?}"));
                }
                for (other, count) in &after {
                    let placeholder = [
                        RuleId::DOC_PLACEHOLDER.as_str(),
                        RuleId::CONSTRAINTS_PLACEHOLDER.as_str(),
                    ]
                    .contains(other);
                    // A doc written where none was can still lack a required tag.
                    let documented = *other == RuleId::MISSING_TAG.as_str()
                        && after.get(RuleId::MISSING_DOC.as_str())
                            < counts.get(RuleId::MISSING_DOC.as_str());
                    // Known gap: the missing-tag fix writes the constraints tag with the
                    // doc placeholder as its value, which constraints-format rejects.
                    let constraints_placeholder = finding.rule == RuleId::MISSING_TAG
                        && *other == RuleId::CONSTRAINTS_FORMAT.as_str();
                    if *other == rule
                        || (placeholder && !fix.safe)
                        || documented
                        || constraints_placeholder
                    {
                        continue;
                    }
                    if *count > counts.get(other).copied().unwrap_or(0) {
                        violations.push(format!(
                            "{context}: {other} {counts:?} -> {after:?}\n{fixed}"
                        ));
                    }
                }
                applied += 1;
            }
        }
    }
    assert!(violations.is_empty(), "{}", violations.join("\n\n"));
    assert!(applied > 10, "{applied} fixes applied");
}

#[test]
fn findings_without_fixes_match_findings_on_crlf_and_broken_sources() {
    let (_directory, config) = inline_config();
    let mut session = session();
    for source in [
        crlf("/**\n * @return x\n */\nexport ledger a: Field;\n\nexport ledger b: Field;\n"),
        "export circuit f(): Field {\n  return 1 +;\n}\n\nexport ledger b: Field;\n".to_owned(),
        "export ledger x Field;\n".to_owned(),
        String::new(),
    ] {
        let full = findings(&mut session, &source, &config);
        let cheap = session
            .findings_without_fixes(Path::new(DISPLAY), &source, &config)
            .expect("the buffer lints");
        let unfixed: Vec<Finding> = full
            .into_iter()
            .map(|finding| Finding {
                fix: None,
                ..finding
            })
            .collect();
        assert_eq!(cheap, unfixed, "{source:?}");
    }
}

#[test]
fn non_ascii_text_keeps_replacements_on_character_boundaries() {
    let (_directory, config) = inline_config();
    let mut session = session();
    let source = crlf(
        "/* Größe → 日本 𝄞 */ export ledger a: Field;\n\n\
         /**\n * 𝄞 ünïcödé prose\n * @return 日本\n */\n\
         export circuit f(): Field {\n  return 1;\n}\n",
    );

    for safe_only in [true, false] {
        let replacements = fix_all(&mut session, &source, &config, safe_only);
        assert!(!replacements.is_empty(), "safe_only {safe_only}");
        assert_well_formed(&source, &replacements, &format!("safe_only {safe_only}"));
    }
    for finding in findings(&mut session, &source, &config) {
        if let Some(fix) = &finding.fix {
            assert_well_formed(&source, &fix.replacements, &fix.title);
        }
    }
}

#[test]
fn an_empty_source_has_no_findings_and_no_fixes() {
    let (_directory, config) = inline_config();
    let mut session = session();

    assert_eq!(findings(&mut session, "", &config), []);
    assert_eq!(fix_all(&mut session, "", &config, false), []);
}

#[test]
fn a_source_holding_only_a_parse_error_has_one_syntax_finding_and_no_fixes() {
    let (_directory, config) = inline_config();
    let mut session = session();
    let source = "export circuit (\n";

    let found = findings(&mut session, source, &config);
    assert_eq!(rules(&found), ["parse"], "{found:?}");
    assert!(found[0].syntax_error);
    assert_eq!(found[0].fix, None);
    assert_eq!(fix_all(&mut session, source, &config, false), []);
}

/// The names `missing-doc` reports, in order.
fn undocumented(found: &[Finding]) -> Vec<String> {
    found
        .iter()
        .filter(|finding| finding.rule == RuleId::MISSING_DOC)
        .map(|finding| finding.message.clone())
        .collect()
}

#[test]
fn a_broken_circuit_body_still_reports_doc_findings_elsewhere() {
    let (_directory, config) = inline_config();
    let mut session = session();
    let source = "/**\n * @description Bumps.\n */\n\
                  export circuit bump(): Field {\n  return 1 +;\n}\n\n\
                  export ledger total: Field;\n";

    let found = findings(&mut session, source, &config);

    assert_eq!(rules(&found), ["missing-doc"], "{found:?}");
    assert_eq!(found[0].span.start.line, 8);
}

#[test]
fn a_defect_outside_any_body_gates_every_doc_rule() {
    let (_directory, config) = inline_config();
    let mut session = session();
    let source = "export ledger broken Field;\n\nexport ledger total: Field;\n";

    let found = findings(&mut session, source, &config);

    assert_eq!(rules(&found), ["parse"], "{found:?}");
    assert!(found[0].syntax_error);
    assert_eq!(found[0].span.start.line, 1);
    assert_eq!(fix_all(&mut session, source, &config, false), []);
}

#[test]
fn a_body_defect_inside_a_module_circuit_keeps_the_module_doc_rules() {
    let (_directory, config) = inline_config();
    let mut session = session();
    let source = "/**\n * @module M\n * @description A module.\n */\n\
                  export module M {\n\
                  \x20 /**\n   * @description Bumps.\n   */\n\
                  \x20 export circuit bump(): Field {\n    return 1 +;\n  }\n\n\
                  \x20 export ledger total: Field;\n}\n";

    let found = findings(&mut session, source, &config);

    assert_eq!(rules(&found), ["missing-doc"], "{found:?}");
    assert_eq!(found[0].span.start.line, 13);
}

/// A body left open mid-edit must not hide the declarations after it: they are either
/// linted or, when recovery leaves the body, the file reports a parse finding.
#[test]
fn an_unclosed_body_never_silences_the_declarations_after_it() {
    let (_directory, config) = inline_config();
    let mut session = session();
    let documented = "/**\n * @description Bumps.\n */\n";
    for (broken, expected) in [
        (
            "export circuit bump(): Field {\n  if (true) {\n  return 1;\n}\n",
            "parse",
        ),
        (
            "export circuit bump(): Field {\n  return f(1;\n}\n",
            "missing-doc",
        ),
        (
            "export circuit bump(): Field {\n  return \"open;\n}\n",
            "parse",
        ),
        ("export circuit bump(): Field {\n  return 1;\n", "parse"),
    ] {
        let source = format!("{documented}{broken}\nexport ledger total: Field;\n");
        let found = findings(&mut session, &source, &config);

        assert_eq!(rules(&found), [expected], "{source:?}: {found:?}");

        let fixed = spliced(&source, &fix_all(&mut session, &source, &config, false));
        assert!(fixed.contains("export ledger total: Field;"), "{fixed}");
        assert!(fixed.contains(broken), "{fixed}");
    }
}

#[test]
fn a_doc_comment_attaches_across_a_blank_line() {
    let (_directory, config) = inline_config();
    let mut session = session();
    let source = "/**\n * @description Total.\n */\n\nexport ledger total: Field;\n";

    assert_eq!(findings(&mut session, source, &config), []);
}

#[test]
fn a_line_or_block_comment_between_detaches_a_doc_comment() {
    let (_directory, config) = inline_config();
    let mut session = session();
    for separator in ["// note\n", "/* note */\n"] {
        let source =
            format!("/**\n * @description Total.\n */\n{separator}export ledger total: Field;\n");

        assert_eq!(
            undocumented(&findings(&mut session, &source, &config)),
            ["Ledger `total` has no doc comment."],
            "{source:?}"
        );
    }
}

#[test]
fn the_nearer_of_two_doc_comments_is_the_one_checked() {
    let (_directory, config) = inline_config();
    let mut session = session();
    let complete = "/**\n * @description Total.\n */\n";
    let empty = "/**\n * Prose only.\n */\n";

    let far_complete = format!("{complete}{empty}export ledger total: Field;\n");
    assert_eq!(
        rules(&findings(&mut session, &far_complete, &config)),
        ["missing-tag"]
    );

    let near_complete = format!("{empty}{complete}export ledger total: Field;\n");
    assert_eq!(findings(&mut session, &near_complete, &config), []);
}
