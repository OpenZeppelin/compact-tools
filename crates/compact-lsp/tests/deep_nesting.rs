//! A source nested past the analyzer's depth limit leaves the server running.

mod common;

use common::{LspClient, initialize, open_and_wait};
use serde_json::json;

const SHALLOW: &str = "export circuit alpha(): Uint<64> {\n  return 1;\n}\n";

fn deep() -> String {
    let parens = 500;
    format!(
        "export circuit f(x: Field): Field {{\n  return {}x{};\n}}\n",
        "(".repeat(parens),
        ")".repeat(parens)
    )
}

#[test]
fn test_a_deeply_nested_source_in_the_workspace_and_opened_leaves_the_server_running() {
    let temp = tempfile::tempdir().expect("tempdir");
    std::fs::write(temp.path().join("Deep.compact"), deep()).expect("written");
    let root_uri = format!("file://{}", temp.path().display());
    let deep_uri = format!("{root_uri}/Deep.compact");
    let shallow_uri = format!("{root_uri}/Shallow.compact");

    let mut client = LspClient::start();
    initialize(&mut client, &root_uri);
    open_and_wait(&mut client, &deep_uri, &deep());
    let position = json!({
        "textDocument": { "uri": deep_uri },
        "position": { "line": 1, "character": 500 }
    });
    for method in [
        "textDocument/hover",
        "textDocument/completion",
        "textDocument/definition",
    ] {
        let response = client.request(method, position.clone());
        assert!(response.get("error").is_none(), "{method}: {response}");
    }
    let tokens = client.request(
        "textDocument/semanticTokens/full",
        json!({ "textDocument": { "uri": deep_uri } }),
    );
    assert!(tokens.get("error").is_none(), "{tokens}");

    open_and_wait(&mut client, &shallow_uri, SHALLOW);
    let symbols = client.request(
        "textDocument/documentSymbol",
        json!({ "textDocument": { "uri": shallow_uri } }),
    );
    assert!(symbols.to_string().contains("\"alpha\""), "{symbols}");
    client.shutdown();
}
