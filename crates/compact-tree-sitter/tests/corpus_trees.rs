//! Upstream's `test/corpus/*.txt` cases, compared the way `tree-sitter test` compares them.

use std::path::{Path, PathBuf};

use tree_sitter::Parser;

/// Cases across every corpus file; a parser change that drops a case fails here.
const CASES: usize = 154;

struct Case {
    file: String,
    name: String,
    source: String,
    expected: String,
    /// `:error`: the tree must hold a defect and is not compared.
    error: bool,
}

fn corpus_files() -> Vec<PathBuf> {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("test/corpus");
    let mut files: Vec<PathBuf> = std::fs::read_dir(&dir)
        .unwrap_or_else(|error| panic!("{} is readable: {error}", dir.display()))
        .map(|entry| entry.expect("a directory entry").path())
        .filter(|path| path.extension().is_some_and(|extension| extension == "txt"))
        .collect();
    files.sort();
    files
}

fn is_rule(line: &str, mark: char) -> bool {
    line.len() >= 3 && line.chars().all(|character| character == mark)
}

/// Splits one corpus file into cases: an `===` header naming the case, the source, a
/// `---` divider, and the expected tree. The source drops the one newline before the
/// divider, as the CLI does.
fn cases(path: &Path) -> Vec<Case> {
    let text = std::fs::read_to_string(path)
        .unwrap_or_else(|error| panic!("{} is readable: {error}", path.display()));
    let file = path
        .file_name()
        .expect("a file name")
        .to_string_lossy()
        .into_owned();
    let lines: Vec<&str> = text.split_inclusive('\n').collect();
    let trimmed = |line: &str| line.trim_end_matches(['\n', '\r']).to_owned();

    let mut cases = Vec::new();
    let mut index = 0;
    while index < lines.len() {
        if !is_rule(&trimmed(lines[index]), '=') {
            assert!(
                lines[index].trim().is_empty(),
                "{file}: text outside a case: {:?}",
                lines[index]
            );
            index += 1;
            continue;
        }

        index += 1;
        let mut name = Vec::new();
        let mut error = false;
        while !is_rule(&trimmed(lines[index]), '=') {
            let line = trimmed(lines[index]);
            match line.trim() {
                ":error" => error = true,
                attribute if attribute.starts_with(':') => {
                    panic!("{file}: unsupported attribute {attribute}")
                }
                _ => name.push(line),
            }
            index += 1;
        }
        index += 1;

        let source_start = index;
        while !is_rule(&trimmed(lines[index]), '-') {
            index += 1;
        }
        let mut source: String = lines[source_start..index].concat();
        source.pop();
        if source.ends_with('\r') {
            source.pop();
        }
        index += 1;

        let expected_start = index;
        while index < lines.len() && !is_rule(&trimmed(lines[index]), '=') {
            index += 1;
        }
        let expected: String = lines[expected_start..index]
            .iter()
            .filter(|line| !line.trim_start().starts_with(';'))
            .copied()
            .collect();

        cases.push(Case {
            file: file.clone(),
            name: name.join(" ").trim().to_owned(),
            source,
            expected,
            error,
        });
    }
    cases
}

/// Parentheses and atoms, whitespace dropped.
fn tokens(sexp: &str) -> Vec<String> {
    let mut tokens = Vec::new();
    let mut atom = String::new();
    for character in sexp.chars() {
        if character == '(' || character == ')' || character.is_whitespace() {
            if !atom.is_empty() {
                tokens.push(std::mem::take(&mut atom));
            }
            if !character.is_whitespace() {
                tokens.push(character.to_string());
            }
        } else {
            atom.push(character);
        }
    }
    if !atom.is_empty() {
        tokens.push(atom);
    }
    tokens
}

/// One-line form with single spaces; field labels (`name:`) dropped when `fields` is false.
fn normalized(sexp: &str, fields: bool) -> String {
    let mut out = String::new();
    for token in tokens(sexp) {
        if !fields && token.ends_with(':') && !token.starts_with('"') {
            continue;
        }
        if token != ")" && !out.is_empty() && !out.ends_with('(') {
            out.push(' ');
        }
        out.push_str(&token);
    }
    out
}

fn has_fields(sexp: &str) -> bool {
    tokens(sexp)
        .iter()
        .any(|token| token.ends_with(':') && !token.starts_with('"'))
}

#[test]
fn every_corpus_case_parses_to_its_expected_tree() {
    let mut parser = Parser::new();
    parser
        .set_language(&compact_tree_sitter::LANGUAGE.into())
        .expect("the generated parser matches the tree-sitter ABI this crate builds against");

    let files = corpus_files();
    assert_eq!(files.len(), 23, "corpus files: {files:?}");

    let mut total = 0;
    let mut failures = Vec::new();
    for path in &files {
        let cases = cases(path);
        assert!(!cases.is_empty(), "{} holds a case", path.display());
        total += cases.len();

        for case in cases {
            let tree = parser
                .parse(&case.source, None)
                .unwrap_or_else(|| panic!("{} / {}: no tree", case.file, case.name));
            let root = tree.root_node();

            if case.error {
                if !root.has_error() {
                    failures.push(format!("{} / {}: expected a defect", case.file, case.name));
                }
                continue;
            }

            let fields = has_fields(&case.expected);
            let actual = normalized(&root.to_sexp(), fields);
            let expected = normalized(&case.expected, fields);
            assert!(
                expected.starts_with("(source_file "),
                "{} / {}: expected tree {expected:?}",
                case.file,
                case.name
            );
            if actual != expected {
                failures.push(format!(
                    "{} / {}\n  expected: {expected}\n  actual:   {actual}",
                    case.file, case.name
                ));
            }
        }
    }

    assert!(
        failures.is_empty(),
        "{} of {total} cases differ:\n{}",
        failures.len(),
        failures.join("\n")
    );
    assert_eq!(total, CASES);
}

#[test]
fn normalization_matches_the_cli_comparison() {
    assert_eq!(
        normalized("(a\n  name: (b)\n  (c (d)))\n", false),
        "(a (b) (c (d)))"
    );
    assert_eq!(normalized("(a name: (b) (c))", true), "(a name: (b) (c))");
    assert_eq!(normalized("(MISSING \";\")", false), "(MISSING \";\")");
    assert!(has_fields("(a name: (b))"));
    assert!(!has_fields("(a (b))"));
}
