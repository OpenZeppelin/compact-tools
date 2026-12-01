//! Validation utilities for Compact identifiers, keywords, and types.

use std::sync::LazyLock;

use regex::Regex;

/// Check if a name is a Compact keyword.
pub fn is_keyword(name: &str) -> bool {
    matches!(
        name,
        "circuit"
            | "witness"
            | "struct"
            | "enum"
            | "module"
            | "import"
            | "export"
            | "ledger"
            | "return"
            | "if"
            | "else"
            | "for"
            | "const"
            | "true"
            | "false"
            | "pure"
            | "sealed"
            | "pragma"
            | "include"
            | "constructor"
            | "contract"
            | "assert"
            | "default"
            | "map"
            | "fold"
            | "disclose"
            | "pad"
            | "as"
            | "of"
            | "prefix"
            | "type"
            | "new"
            | "from"
            | "slice"
            | "implements"
            | "emit"
    )
}

/// Check if a name is a built-in type.
///
/// The canonical list lives in `compact-analyzer` (used by the parser for
/// semantic-token highlighting); re-exported here so the LSP shares one source.
pub use compact_analyzer::is_builtin_type;

/// The grammar's `id` rule.
static IDENTIFIER: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^[\p{L}\p{Nl}_$][\p{L}\p{Nl}\p{Mn}\p{Mc}\p{Nd}\p{Pc}$]*$")
        .expect("identifier pattern is valid")
});

/// One character the grammar allows after the first in an identifier.
static IDENTIFIER_CHAR: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^[\p{L}\p{Nl}\p{Mn}\p{Mc}\p{Nd}\p{Pc}$]$")
        .expect("identifier character pattern is valid")
});

/// Check if a name is a valid Compact identifier.
pub fn is_valid_identifier(name: &str) -> bool {
    IDENTIFIER.is_match(name)
}

/// Whether `c` can appear in a Compact identifier.
pub fn is_identifier_char(c: char) -> bool {
    IDENTIFIER_CHAR.is_match(c.encode_utf8(&mut [0; 4]))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_is_keyword() {
        assert!(is_keyword("circuit"));
        assert!(is_keyword("struct"));
        assert!(is_keyword("enum"));
        assert!(is_keyword("ledger"));
        assert!(is_keyword("witness"));
        assert!(is_keyword("return"));
        assert!(is_keyword("if"));
        assert!(is_keyword("else"));
        assert!(is_keyword("for"));
        assert!(is_keyword("const"));
        assert!(is_keyword("pure"));
        // 0.21 keywords
        assert!(is_keyword("type"));
        assert!(is_keyword("new"));
        assert!(is_keyword("from"));
        assert!(is_keyword("slice"));
        // 0.26/0.27 keywords (reserved by the 0.35 compiler)
        assert!(is_keyword("implements"));
        assert!(is_keyword("emit"));
    }

    #[test]
    fn test_is_keyword_negative() {
        assert!(!is_keyword("foo"));
        assert!(!is_keyword("myCircuit"));
        assert!(!is_keyword("Field"));
        assert!(!is_keyword("Boolean"));
        assert!(!is_keyword(""));
        // Reserved-but-not-active words are not Compact keywords
        assert!(!is_keyword("while"));
        assert!(!is_keyword("let"));
        assert!(!is_keyword("public"));
        assert!(!is_keyword("private"));
    }

    #[test]
    fn test_is_builtin_type() {
        assert!(is_builtin_type("Field"));
        assert!(is_builtin_type("Boolean"));
        assert!(is_builtin_type("Uint"));
        assert!(is_builtin_type("Bytes"));
        assert!(is_builtin_type("Vector"));
        assert!(is_builtin_type("Opaque"));
        assert!(is_builtin_type("Counter"));
        assert!(is_builtin_type("Map"));
        assert!(is_builtin_type("Set"));
        assert!(is_builtin_type("Cell"));
        assert!(is_builtin_type("List"));
        assert!(is_builtin_type("MerkleTree"));
        assert!(is_builtin_type("HistoricMerkleTree"));
        assert!(is_builtin_type("Kernel"));
        assert!(is_builtin_type("ContractAddress"));
        assert!(is_builtin_type("UserAddress"));
        assert!(is_builtin_type("ShieldedCoinInfo"));
        assert!(is_builtin_type("QualifiedShieldedCoinInfo"));
        assert!(is_builtin_type("ShieldedSendResult"));
        assert!(is_builtin_type("MerkleTreeDigest"));
        assert!(is_builtin_type("Maybe"));
        assert!(is_builtin_type("Either"));
        assert!(is_builtin_type("JubjubPoint"));
        assert!(is_builtin_type("MerkleTreePathEntry"));
        assert!(is_builtin_type("MerkleTreePath"));
        assert!(is_builtin_type("ZswapCoinPublicKey"));
        // 0.26/0.27 additions
        assert!(is_builtin_type("PublicAddress"));
        assert!(is_builtin_type("Curve25519Base"));
        assert!(is_builtin_type("Curve25519Scalar"));
        assert!(is_builtin_type("Curve25519Point"));
        assert!(is_builtin_type("Secp256r1Base"));
        assert!(is_builtin_type("Secp256r1Scalar"));
        assert!(is_builtin_type("Secp256r1Point"));
    }

    #[test]
    fn test_is_builtin_type_negative() {
        assert!(!is_builtin_type("field"));
        assert!(!is_builtin_type("boolean"));
        assert!(!is_builtin_type("MyStruct"));
        assert!(!is_builtin_type("circuit"));
        assert!(!is_builtin_type(""));
        // Pre-0.21 names that were renamed/removed
        assert!(!is_builtin_type("CoinInfo"));
        assert!(!is_builtin_type("QualifiedCoinInfo"));
        assert!(!is_builtin_type("SendResult"));
        assert!(!is_builtin_type("CurvePoint"));
        assert!(!is_builtin_type("Void"));
        assert!(!is_builtin_type("Address"));
    }

    #[test]
    fn test_is_valid_identifier() {
        assert!(is_valid_identifier("foo"));
        assert!(is_valid_identifier("_bar"));
        assert!(is_valid_identifier("a1"));
        assert!(is_valid_identifier("myFunction"));
        assert!(is_valid_identifier("_"));
        assert!(is_valid_identifier("_123"));
        assert!(is_valid_identifier("camelCase"));
        assert!(is_valid_identifier("snake_case"));
    }

    #[test]
    fn test_is_valid_identifier_invalid() {
        assert!(!is_valid_identifier(""));
        assert!(!is_valid_identifier("123"));
        assert!(!is_valid_identifier("123abc"));
        assert!(!is_valid_identifier("-foo"));
        assert!(!is_valid_identifier("foo-bar"));
        assert!(!is_valid_identifier("foo bar"));
    }

    #[test]
    fn test_is_valid_identifier_follows_the_grammar_classes() {
        for name in ["a$b", "$", "$x", "é", "x\u{0301}", "x\u{203F}y", "Ⅻ"] {
            assert!(is_valid_identifier(name), "{name}");
        }
        for name in ["total²", "\u{0301}x", "Ⓐ", "x\u{00B7}", "1a"] {
            assert!(!is_valid_identifier(name), "{name}");
        }
    }
}
