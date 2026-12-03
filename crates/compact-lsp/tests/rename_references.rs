//! End-to-end coverage for rename and Find References: which files and which
//! occurrences an edit may touch. No compiler is required.

mod common;

use std::collections::BTreeMap;
use std::path::Path;

use common::{LspClient, change_range, initialize, open_and_wait};
use serde_json::{Value, json};

/// A workspace on disk, scanned by a started server.
struct Workspace {
    client: LspClient,
    root: tempfile::TempDir,
}

impl Workspace {
    fn new(files: &[(&str, &str)]) -> Self {
        let root = tempfile::tempdir().expect("tempdir");
        for (name, text) in files {
            let path = root.path().join(name);
            std::fs::create_dir_all(path.parent().expect("parent")).expect("mkdir");
            std::fs::write(path, text).expect("write fixture");
        }
        let mut client = LspClient::start();
        initialize(&mut client, &format!("file://{}", root.path().display()));
        client.wait_for_log_message("server ready");
        Self { client, root }
    }

    fn uri(&self, name: &str) -> String {
        format!("file://{}", self.root.path().join(name).display())
    }

    fn open(&mut self, name: &str) -> String {
        let uri = self.uri(name);
        let text = std::fs::read_to_string(self.root.path().join(name)).expect("read fixture");
        open_and_wait(&mut self.client, &uri, &text);
        uri
    }

    fn rename(&mut self, name: &str, (line, character): (u32, u32), new_name: &str) -> Value {
        let uri = self.uri(name);
        self.client.request(
            "textDocument/rename",
            json!({
                "textDocument": { "uri": uri },
                "position": { "line": line, "character": character },
                "newName": new_name
            }),
        )
    }

    fn references(&mut self, name: &str, (line, character): (u32, u32)) -> Value {
        let uri = self.uri(name);
        self.client.request(
            "textDocument/references",
            json!({
                "textDocument": { "uri": uri },
                "position": { "line": line, "character": character },
                "context": { "includeDeclaration": true }
            }),
        )
    }
}

/// Reference locations as sorted `(file name, line, character)`.
fn locations(response: &Value) -> Vec<(String, u32, u32)> {
    let mut out: Vec<(String, u32, u32)> = response
        .get("result")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|loc| {
            let uri = loc.get("uri")?.as_str()?;
            let line = loc.pointer("/range/start/line")?.as_u64()? as u32;
            let character = loc.pointer("/range/start/character")?.as_u64()? as u32;
            Some((file_name(uri), line, character))
        })
        .collect();
    out.sort();
    out
}

fn at(file: &str, line: u32, character: u32) -> (String, u32, u32) {
    (file.to_string(), line, character)
}

/// Position of the `nth` (0-based) occurrence of `needle` in `source`.
fn nth(source: &str, needle: &str, n: usize) -> (u32, u32) {
    source
        .lines()
        .enumerate()
        .flat_map(|(line, text)| {
            text.match_indices(needle)
                .map(move |(col, _)| (line as u32, col as u32))
        })
        .nth(n)
        .unwrap_or_else(|| panic!("occurrence {n} of `{needle}` not found"))
}

fn file_name(uri: &str) -> String {
    Path::new(uri)
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default()
}

/// Rename edits as `file name -> sorted [(line, character, newText)]`.
fn edits(response: &Value) -> BTreeMap<String, Vec<(u32, u32, String)>> {
    let mut out: BTreeMap<String, Vec<(u32, u32, String)>> = BTreeMap::new();
    let Some(changes) = response
        .pointer("/result/changes")
        .and_then(Value::as_object)
    else {
        return out;
    };
    for (uri, list) in changes {
        let entry = out.entry(file_name(uri)).or_default();
        for edit in list.as_array().into_iter().flatten() {
            let line = edit.pointer("/range/start/line").and_then(Value::as_u64);
            let character = edit
                .pointer("/range/start/character")
                .and_then(Value::as_u64);
            let text = edit.get("newText").and_then(Value::as_str);
            if let (Some(line), Some(character), Some(text)) = (line, character, text) {
                entry.push((line as u32, character as u32, text.to_string()));
            }
        }
        entry.sort();
    }
    out
}

fn edit(line: u32, character: u32, text: &str) -> (u32, u32, String) {
    (line, character, text.to_string())
}

#[test]
fn test_field_rename_uses_unsaved_buffer_positions() {
    let main = "struct S {\n    amount: Uint<64>,\n}\n\ncircuit f(s: S): Uint<64> {\n    return s.amount;\n}\n";
    let mut ws = Workspace::new(&[("main.compact", main)]);
    let uri = ws.open("main.compact");

    // Two unsaved lines above the circuit move the use from line 5 to line 7.
    change_range(&mut ws.client, &uri, 2, 3, 0, 3, 0, "\n\n");
    ws.client.wait_for_publish_until(&uri, |p| {
        p.get("version").and_then(Value::as_i64) == Some(2)
    });

    let response = ws.rename("main.compact", (1, 4), "total");
    let expected = BTreeMap::from([(
        "main.compact".to_string(),
        vec![edit(1, 4, "total"), edit(7, 13, "total")],
    )]);
    assert_eq!(edits(&response), expected, "{response}");
}

#[test]
fn test_cross_file_rename_uses_unsaved_importer_positions() {
    let lib = "export circuit total(): Uint<64> {\n    return 1;\n}\n";
    let main = "import \"./lib\";\n\ncircuit f(): Uint<64> {\n    return total();\n}\n";
    let mut ws = Workspace::new(&[("lib.compact", lib), ("main.compact", main)]);
    ws.open("lib.compact");
    let main_uri = ws.open("main.compact");

    change_range(&mut ws.client, &main_uri, 2, 1, 0, 1, 0, "\n\n");
    ws.client.wait_for_publish_until(&main_uri, |p| {
        p.get("version").and_then(Value::as_i64) == Some(2)
    });

    let response = ws.rename("lib.compact", nth(lib, "total", 0), "sum");
    let expected = BTreeMap::from([
        ("lib.compact".to_string(), vec![edit(0, 15, "sum")]),
        ("main.compact".to_string(), vec![edit(5, 11, "sum")]),
    ]);
    assert_eq!(edits(&response), expected, "{response}");
}

const LIB: &str = "export circuit total(): Uint<64> {\n    return 1;\n}\n";
const PLAIN: &str = "import \"./lib\";\n\ncircuit a(): Uint<64> {\n    return total();\n}\n";
const PREFIXED: &str =
    "import \"./lib\" prefix Lib_;\n\ncircuit b(): Uint<64> {\n    return Lib_total();\n}\n";
const SELECTIVE: &str =
    "import { total } from \"./lib\";\n\ncircuit c(): Uint<64> {\n    return total();\n}\n";

fn importers() -> Workspace {
    let mut ws = Workspace::new(&[
        ("lib.compact", LIB),
        ("plain.compact", PLAIN),
        ("prefixed.compact", PREFIXED),
        ("selective.compact", SELECTIVE),
    ]);
    ws.open("plain.compact");
    ws.open("prefixed.compact");
    ws
}

/// `total` renamed to `sum` in the library and all three importers.
fn renamed_total() -> BTreeMap<String, Vec<(u32, u32, String)>> {
    BTreeMap::from([
        ("lib.compact".to_string(), vec![edit(0, 15, "sum")]),
        ("plain.compact".to_string(), vec![edit(3, 11, "sum")]),
        ("prefixed.compact".to_string(), vec![edit(3, 11, "Lib_sum")]),
        (
            "selective.compact".to_string(),
            vec![edit(0, 9, "sum"), edit(3, 11, "sum")],
        ),
    ])
}

#[test]
fn test_rename_from_plain_importer_renames_the_declaration() {
    let mut ws = importers();
    let response = ws.rename("plain.compact", nth(PLAIN, "total", 0), "sum");
    assert_eq!(edits(&response), renamed_total(), "{response}");
}

#[test]
fn test_references_from_importer_include_the_declaration() {
    let mut ws = importers();
    let response = ws.references("plain.compact", nth(PLAIN, "total", 0));
    let expected = vec![
        at("lib.compact", 0, 15),
        at("plain.compact", 3, 11),
        at("prefixed.compact", 3, 11),
        at("selective.compact", 0, 9),
        at("selective.compact", 3, 11),
    ];
    assert_eq!(locations(&response), expected, "{response}");
}

#[test]
fn test_rename_from_prefixed_importer_keeps_the_prefix() {
    let mut ws = importers();
    let response = ws.rename("prefixed.compact", nth(PREFIXED, "Lib_total", 0), "Lib_sum");
    assert_eq!(edits(&response), renamed_total(), "{response}");

    let response = ws.rename("prefixed.compact", nth(PREFIXED, "Lib_total", 0), "sum");
    assert_eq!(
        response.pointer("/error/code").and_then(Value::as_i64),
        Some(-32602),
        "a new name without the import prefix is rejected: {response}"
    );
}

#[test]
fn test_type_rename_reaches_prefixed_member_access_bases() {
    let phase = "export enum Phase { day, night }\n";
    let caller = "import \"./phase\" prefix P_;\n\ncircuit f(p: P_Phase): Boolean {\n    return p == P_Phase.day;\n}\n";
    let mut ws = Workspace::new(&[("phase.compact", phase), ("caller.compact", caller)]);
    ws.open("phase.compact");
    ws.open("caller.compact");

    let response = ws.rename("phase.compact", nth(phase, "Phase", 0), "Status");
    let expected = BTreeMap::from([
        ("phase.compact".to_string(), vec![edit(0, 12, "Status")]),
        (
            "caller.compact".to_string(),
            vec![edit(2, 13, "P_Status"), edit(3, 16, "P_Status")],
        ),
    ]);
    assert_eq!(edits(&response), expected, "{response}");
}

#[test]
fn test_rename_skips_files_that_do_not_import_the_declaration() {
    let a = "export circuit check(): Boolean {\n    return true;\n}\n";
    let b = "circuit check(): Boolean {\n    return true;\n}\n\ncircuit allow(): Boolean {\n    return false;\n}\n\nexport circuit run(): Boolean {\n    return check();\n}\n";
    let mut ws = Workspace::new(&[("a.compact", a), ("b.compact", b)]);
    ws.open("a.compact");

    let response = ws.rename("a.compact", nth(a, "check", 0), "allow");
    let expected = BTreeMap::from([("a.compact".to_string(), vec![edit(0, 15, "allow")])]);
    assert_eq!(edits(&response), expected, "{response}");

    let response = ws.references("a.compact", nth(a, "check", 0));
    assert_eq!(locations(&response), [at("a.compact", 0, 15)], "{response}");
}

#[test]
fn test_rename_keeps_an_alias_that_ends_with_the_old_name() {
    let lib = "export circuit Foo(): Boolean {\n    return true;\n}\n";
    let main = "import { Foo as MyFoo } from \"./lib\";\n\ncircuit f(): Boolean {\n    return MyFoo();\n}\n";
    let mut ws = Workspace::new(&[("lib.compact", lib), ("main.compact", main)]);
    ws.open("lib.compact");
    ws.open("main.compact");

    let response = ws.rename("lib.compact", nth(lib, "Foo", 0), "Bar");
    let expected = BTreeMap::from([
        ("lib.compact".to_string(), vec![edit(0, 15, "Bar")]),
        ("main.compact".to_string(), vec![edit(0, 9, "Bar")]),
    ]);
    assert_eq!(edits(&response), expected, "{response}");
}

#[test]
fn test_rename_skips_selective_imports_of_other_names() {
    let lib = "export circuit total(): Uint<64> {\n    return 1;\n}\n\nexport circuit other(): Uint<64> {\n    return 2;\n}\n";
    let main = "import { other } from \"./lib\";\n\ncircuit total(): Uint<64> {\n    return other();\n}\n\nexport circuit g(): Uint<64> {\n    return total();\n}\n";
    let mut ws = Workspace::new(&[("lib.compact", lib), ("main.compact", main)]);
    ws.open("lib.compact");

    let response = ws.rename("lib.compact", nth(lib, "total", 0), "sum");
    let expected = BTreeMap::from([("lib.compact".to_string(), vec![edit(0, 15, "sum")])]);
    assert_eq!(edits(&response), expected, "{response}");
}

#[test]
fn test_alias_rename_updates_the_binding_and_keeps_the_export() {
    let lib = "export struct Order {\n    id: Uint<64>,\n}\n";
    let main = "import { Order as O } from \"./lib\";\n\ncircuit f(o: O): O {\n    return o;\n}\n";
    let mut ws = Workspace::new(&[("lib.compact", lib), ("main.compact", main)]);
    ws.open("main.compact");

    let response = ws.rename("main.compact", nth(main, "O", 2), "Purchase");
    let expected = BTreeMap::from([(
        "main.compact".to_string(),
        vec![
            edit(0, 18, "Purchase"),
            edit(2, 13, "Purchase"),
            edit(2, 17, "Purchase"),
        ],
    )]);
    assert_eq!(edits(&response), expected, "{response}");
}

#[test]
fn test_rename_rejects_a_built_in_type() {
    let main = "export ledger totalSupply: Counter;\n";
    let mut ws = Workspace::new(&[("main.compact", main)]);
    ws.open("main.compact");

    let response = ws.rename("main.compact", nth(main, "Counter", 0), "Foo");
    assert_eq!(
        response.pointer("/error/code").and_then(Value::as_i64),
        Some(-32602),
        "{response}"
    );
}

#[test]
fn test_rename_refuses_a_document_with_lone_carriage_returns() {
    let main = "// x\ry\ncircuit foo(): [] {}\nledger bar: Field;\n";
    let mut ws = Workspace::new(&[("main.compact", main)]);
    ws.open("main.compact");

    let response = ws.rename("main.compact", (2, 8), "bar");
    assert_eq!(
        response.pointer("/error/code").and_then(Value::as_i64),
        Some(-32602),
        "{response}"
    );
}

#[test]
fn test_field_rename_resolves_each_receiver_in_its_own_circuit() {
    let main = "struct Gate {\n    owner: Field,\n}\n\nstruct Payment {\n    owner: Field,\n    recipient: Field,\n}\n\ncircuit g(x: Gate): Field {\n    return x.owner;\n}\n\ncircuit p(x: Payment): Field {\n    return x.owner;\n}\n";
    let mut ws = Workspace::new(&[("main.compact", main)]);
    ws.open("main.compact");

    let expected = BTreeMap::from([(
        "main.compact".to_string(),
        vec![edit(1, 4, "recipient"), edit(10, 13, "recipient")],
    )]);
    let response = ws.rename("main.compact", (1, 4), "recipient");
    assert_eq!(edits(&response), expected, "{response}");

    // From the use in `p`, the receiver is a `Payment`.
    let response = ws.references("main.compact", (14, 13));
    assert_eq!(
        locations(&response),
        [at("main.compact", 5, 4), at("main.compact", 14, 13)],
        "{response}"
    );
}

#[test]
fn test_contract_circuit_rename_resolves_each_receiver_in_its_own_circuit() {
    let main = "contract A {\n    circuit go(): Boolean;\n}\n\ncontract B {\n    circuit go(): Boolean;\n}\n\ncircuit a(x: A): Boolean {\n    return x.go();\n}\n\ncircuit b(x: B): Boolean {\n    return x.go();\n}\n";
    let mut ws = Workspace::new(&[("main.compact", main)]);
    ws.open("main.compact");

    let response = ws.rename("main.compact", (1, 12), "run");
    let expected = BTreeMap::from([(
        "main.compact".to_string(),
        vec![edit(1, 12, "run"), edit(9, 13, "run")],
    )]);
    assert_eq!(edits(&response), expected, "{response}");
}

const TOKEN: &str = "export contract Token {\n    circuit transfer(): Boolean;\n}\n";

#[test]
fn test_contract_circuit_rename_follows_the_plain_import() {
    let main =
        "import \"./b/token\";\n\ncircuit f(t: Token): Boolean {\n    return t.transfer();\n}\n";
    let mut ws = Workspace::new(&[
        ("a/token.compact", TOKEN),
        ("b/token.compact", TOKEN),
        ("main.compact", main),
    ]);
    ws.open("main.compact");

    let response = ws.rename("main.compact", nth(main, "transfer", 0), "send");
    let changed: Vec<String> = response
        .pointer("/result/changes")
        .and_then(Value::as_object)
        .map(|changes| changes.keys().cloned().collect())
        .unwrap_or_default();
    assert_eq!(changed.len(), 2, "{response}");
    assert!(
        changed.iter().any(|uri| uri.ends_with("/b/token.compact")),
        "{response}"
    );
    assert!(
        changed.iter().any(|uri| uri.ends_with("/main.compact")),
        "{response}"
    );
}

#[test]
fn test_contract_circuit_rename_refuses_an_ambiguous_unimported_type() {
    let main = "circuit f(t: Token): Boolean {\n    return t.transfer();\n}\n";
    let mut ws = Workspace::new(&[
        ("a/token.compact", TOKEN),
        ("b/token.compact", TOKEN),
        ("main.compact", main),
    ]);
    ws.open("main.compact");

    let response = ws.rename("main.compact", nth(main, "transfer", 0), "send");
    assert!(
        response.get("result").is_none_or(Value::is_null),
        "{response}"
    );
}

#[test]
fn test_alias_rename_stays_in_its_file() {
    let lib = "export struct Order {\n    id: Uint<64>,\n}\n";
    let a =
        "import { Order as O } from \"./lib\";\n\nexport circuit fa(o: O): O {\n    return o;\n}\n";
    let b = "import \"./a\";\n\nstruct O {\n    v: Field,\n}\n\ncircuit fb(o: O): O {\n    return o;\n}\n";
    let mut ws = Workspace::new(&[("lib.compact", lib), ("a.compact", a), ("b.compact", b)]);
    ws.open("a.compact");
    ws.open("b.compact");

    let response = ws.rename("a.compact", nth(a, "O", 1), "P");
    let expected = BTreeMap::from([(
        "a.compact".to_string(),
        vec![edit(0, 18, "P"), edit(2, 21, "P"), edit(2, 25, "P")],
    )]);
    assert_eq!(edits(&response), expected, "{response}");
}

const MODULE_LIB: &str =
    "module Lib {\n    export circuit total(): Field {\n        return 1 as Field;\n    }\n}\n";

#[test]
fn test_export_rename_keeps_a_local_circuit_beside_an_aliased_import() {
    // `total` in `f` calls the local circuit; only the import element names the export.
    let main = "import { total as foreign } from \"./Lib\";\n\ncircuit total(): Field {\n    return 2 as Field;\n}\n\nexport circuit f(): Field {\n    return total() + foreign();\n}\n";
    let mut ws = Workspace::new(&[("Lib.compact", MODULE_LIB), ("main.compact", main)]);
    ws.open("Lib.compact");

    let response = ws.rename("Lib.compact", nth(MODULE_LIB, "total", 0), "amount");
    assert_eq!(
        edits(&response),
        BTreeMap::from([
            ("Lib.compact".to_string(), vec![edit(1, 19, "amount")]),
            ("main.compact".to_string(), vec![edit(0, 9, "amount")]),
        ]),
        "{response}"
    );
}

#[test]
fn test_rename_of_an_unexported_declaration_stays_in_its_file() {
    let lib = "module Lib {\n    circuit total(): Field {\n        return 1 as Field;\n    }\n\n    export circuit other(): Field {\n        return total();\n    }\n}\n";
    let main = "import \"./Lib\";\n\ncircuit total(): Field {\n    return 2 as Field;\n}\n\nexport circuit f(): Field {\n    return total();\n}\n";
    let mut ws = Workspace::new(&[("Lib.compact", lib), ("main.compact", main)]);
    ws.open("Lib.compact");

    let response = ws.rename("Lib.compact", nth(lib, "total", 0), "amount");
    assert_eq!(
        edits(&response),
        BTreeMap::from([(
            "Lib.compact".to_string(),
            vec![edit(1, 12, "amount"), edit(6, 15, "amount")]
        )]),
        "{response}"
    );
}

#[test]
fn test_rename_reaches_a_selective_import_with_a_prefix() {
    let main = "import { total } from \"./Lib\" prefix P_;\n\nexport circuit f(): Field {\n    return P_total();\n}\n";
    let expected = BTreeMap::from([
        ("Lib.compact".to_string(), vec![edit(1, 19, "amount")]),
        (
            "main.compact".to_string(),
            vec![edit(0, 9, "amount"), edit(3, 11, "P_amount")],
        ),
    ]);
    let mut ws = Workspace::new(&[("Lib.compact", MODULE_LIB), ("main.compact", main)]);
    ws.open("Lib.compact");
    ws.open("main.compact");

    let from_declaration = ws.rename("Lib.compact", nth(MODULE_LIB, "total", 0), "amount");
    assert_eq!(edits(&from_declaration), expected, "{from_declaration}");
    let from_use = ws.rename("main.compact", nth(main, "P_total", 0), "P_amount");
    assert_eq!(edits(&from_use), expected, "{from_use}");
}

#[test]
fn test_prefixed_alias_rename_edits_the_alias_and_its_uses() {
    let main = "import { total as counter } from \"./Lib\" prefix P_;\n\nexport circuit f(): Field {\n    return P_counter();\n}\n";
    let mut ws = Workspace::new(&[("Lib.compact", MODULE_LIB), ("main.compact", main)]);
    ws.open("main.compact");

    let response = ws.rename("main.compact", nth(main, "P_counter", 0), "P_amount");
    assert_eq!(
        edits(&response),
        BTreeMap::from([(
            "main.compact".to_string(),
            vec![edit(0, 18, "amount"), edit(3, 11, "P_amount")]
        )]),
        "{response}"
    );
}

#[test]
fn test_rename_from_the_exported_name_of_an_aliased_import() {
    let main = "import { total as counter } from \"./Lib\";\n\nexport circuit f(): Field {\n    return counter();\n}\n";
    let mut ws = Workspace::new(&[("Lib.compact", MODULE_LIB), ("main.compact", main)]);
    ws.open("main.compact");

    let response = ws.rename("main.compact", nth(main, "total", 0), "amount");
    assert_eq!(
        edits(&response),
        BTreeMap::from([
            ("Lib.compact".to_string(), vec![edit(1, 19, "amount")]),
            ("main.compact".to_string(), vec![edit(0, 9, "amount")]),
        ]),
        "{response}"
    );
}

#[test]
fn test_rename_and_references_follow_an_include() {
    let lib = "circuit total(): Field {\n    return 1 as Field;\n}\n";
    let main = "include \"./Lib\";\n\nexport circuit f(): Field {\n    return total();\n}\n";
    let expected = BTreeMap::from([
        ("Lib.compact".to_string(), vec![edit(0, 8, "amount")]),
        ("main.compact".to_string(), vec![edit(3, 11, "amount")]),
    ]);
    let mut ws = Workspace::new(&[("Lib.compact", lib), ("main.compact", main)]);
    ws.open("Lib.compact");
    ws.open("main.compact");

    let from_declaration = ws.rename("Lib.compact", (0, 8), "amount");
    assert_eq!(edits(&from_declaration), expected, "{from_declaration}");
    let from_use = ws.rename("main.compact", (3, 11), "amount");
    assert_eq!(edits(&from_use), expected, "{from_use}");
    let references = ws.references("Lib.compact", (0, 8));
    assert_eq!(
        locations(&references),
        [at("Lib.compact", 0, 8), at("main.compact", 3, 11)],
        "{references}"
    );
}

#[test]
fn test_cross_file_rename_uses_the_lines_of_a_lone_cr_importer() {
    let main = "import \"./Lib\";\rexport circuit f(): Field { return total(); }\r";
    let mut ws = Workspace::new(&[("Lib.compact", MODULE_LIB), ("main.compact", main)]);
    ws.open("Lib.compact");

    let response = ws.rename("Lib.compact", nth(MODULE_LIB, "total", 0), "amount");
    assert_eq!(
        edits(&response),
        BTreeMap::from([
            ("Lib.compact".to_string(), vec![edit(1, 19, "amount")]),
            ("main.compact".to_string(), vec![edit(1, 35, "amount")]),
        ]),
        "{response}"
    );
}

#[test]
fn test_imported_enum_alias_rename_edits_its_member_bases() {
    let lib = "module Lib {\n    export enum Color { red, blue }\n}\n";
    let main = "import { Color as Hue } from \"./Lib\";\n\nexport circuit f(): Hue {\n    return Hue.red;\n}\n";
    let mut ws = Workspace::new(&[("Lib.compact", lib), ("main.compact", main)]);
    ws.open("main.compact");

    let response = ws.rename("main.compact", nth(main, "Hue", 0), "Tint");
    assert_eq!(
        edits(&response),
        BTreeMap::from([(
            "main.compact".to_string(),
            vec![
                edit(0, 18, "Tint"),
                edit(2, 20, "Tint"),
                edit(3, 11, "Tint")
            ]
        )]),
        "{response}"
    );
}

#[test]
fn test_rename_rejects_an_invalid_name_after_the_prefix() {
    let main =
        "import \"./Lib\" prefix P_;\n\nexport circuit f(): Field {\n    return P_total();\n}\n";
    let mut ws = Workspace::new(&[("Lib.compact", MODULE_LIB), ("main.compact", main)]);
    ws.open("main.compact");

    let response = ws.rename("main.compact", nth(main, "P_total", 0), "P_2nd");
    assert!(response.get("error").is_some(), "{response}");
}

#[test]
fn test_field_rename_skips_a_lambda_parameter_after_its_lambda() {
    let main = "struct A {\n    owner: Field;\n}\n\nstruct B {\n    owner: Field;\n}\n\nexport circuit f(x: A, ys: Vector<1, B>): Field {\n    const ignored = map((x: B): Field => x.owner, ys);\n    return x.owner;\n}\n";
    let mut ws = Workspace::new(&[("main.compact", main)]);
    ws.open("main.compact");

    let response = ws.rename("main.compact", (1, 4), "member");
    assert_eq!(
        edits(&response),
        BTreeMap::from([(
            "main.compact".to_string(),
            vec![edit(1, 4, "member"), edit(10, 13, "member")]
        )]),
        "{response}"
    );
}
