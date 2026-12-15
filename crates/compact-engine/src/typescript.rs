//! TypeScript to JavaScript at load: strip-only first, swc's Transform mode when the file
//! needs more than erasure.
//!
//! Strip-only replaces types with whitespace, so every position in the output is the
//! position in the `.ts` file and no source map is needed. Enums, non-`declare`
//! namespaces and parameter properties need code, so those files go through Transform,
//! which returns a source map. Both keep class fields with define semantics (`x!: T` is an
//! own property), as vitest does, and neither elides imports: a type-only name imported
//! without `type` fails at link.
//!
//! A file nested past [`nesting::LIMIT`](crate::nesting::LIMIT) is refused before swc
//! sees it. A long flat operator chain is not caught by that guard and can still overflow
//! the stack inside swc, which aborts the process.

use std::sync::{Arc, Mutex, PoisonError};

use deno_ast::swc::common::errors::{DiagnosticBuilder, Emitter, HANDLER, Handler};
use deno_ast::swc::common::sync::Lrc;
use deno_ast::swc::common::{GLOBALS, Globals, SourceMap, Span};
use deno_ast::swc::parser::TsSyntax;
use deno_ast::swc::transforms::typescript;
use deno_core::url::Url;
use swc_ts_fast_strip::{ErrorCode, Mode, Options, TransformConfig, TransformOutput};

use crate::error::CodedError;
use crate::nesting;

/// JavaScript made from one TypeScript file.
#[derive(Debug)]
pub(crate) struct Output {
    pub code: String,
    /// Present only when the Transform pass ran.
    pub source_map: Option<Vec<u8>>,
}

/// Turns the TypeScript `source` of the module at `url` into JavaScript.
///
/// # Errors
/// `ERR_INVALID_TYPESCRIPT_SYNTAX` with each diagnostic as `file:line:col: message` for a
/// file swc cannot parse or transform; `ERR_ENGINE_NESTING_TOO_DEEP` for a file nested past
/// the guard.
pub(crate) fn transpile(url: &Url, source: String) -> Result<Output, CodedError> {
    check_nesting(url.as_str(), &source)?;
    // `operate` consumes the source and never hands it back, so the fallback needs a copy.
    let output = match run(url.as_str(), source.clone(), Mode::StripOnly) {
        Err(Failure::Unsupported(_)) => run(url.as_str(), source, Mode::Transform),
        stripped => stripped,
    };
    output.map_err(|failure| match failure {
        Failure::Invalid(text) => invalid(url, &text),
        Failure::Unsupported(_) => invalid(url, "unsupported syntax"),
    })
}

/// Strip-only with no Transform fallback: the output has the input's every line and
/// column. `name` stands for the file in messages.
///
/// # Errors
/// The message: the nesting guard's, swc's diagnostics, or why the file needs code.
pub(crate) fn strip_only(name: &str, source: &str) -> Result<String, String> {
    check_nesting(name, source).map_err(|error| error.to_string())?;
    match run(name, source.to_owned(), Mode::StripOnly) {
        Ok(output) => Ok(output.code),
        Err(Failure::Invalid(text)) => Err(text),
        Err(Failure::Unsupported(text)) => Err(format!(
            "it needs more than type erasure (an enum, a namespace with values, a parameter property or `import x =`):\n{text}"
        )),
    }
}

fn check_nesting(name: &str, source: &str) -> Result<(), CodedError> {
    if nesting::exceeds(source, nesting::LIMIT) {
        return Err(CodedError::new(
            "RangeError",
            "ERR_ENGINE_NESTING_TOO_DEEP",
            format!(
                "{name} nests brackets deeper than {}: compact-engine does not load it",
                nesting::LIMIT
            ),
        ));
    }
    Ok(())
}

enum Failure {
    /// Syntax strip-only cannot erase, with its diagnostics: the Transform pass handles it.
    Unsupported(String),
    /// The captured diagnostics.
    Invalid(String),
}

fn run(filename: &str, source: String, mode: Mode) -> Result<Output, Failure> {
    let source_map: Lrc<SourceMap> = Lrc::default();
    let diagnostics = Diagnostics::default();
    let handler = Handler::with_emitter(true, false, Box::new(diagnostics.clone()));
    let transform = matches!(mode, Mode::Transform);
    let options = Options {
        module: Some(true),
        filename: Some(filename.to_owned()),
        parser: TsSyntax {
            tsx: false,
            decorators: false,
            dts: false,
            no_early_errors: true,
            disallow_ambiguous_jsx_like: true,
        },
        mode,
        transform: transform.then(|| TransformConfig {
            typescript: typescript::Config {
                verbatim_module_syntax: true,
                native_class_properties: true,
                ts_enum_is_mutable: true,
                no_empty_export: true,
                ..Default::default()
            },
        }),
        deprecated_ts_module_as_error: Some(true),
        source_map: transform,
    };
    // The stripper reports through the scoped HANDLER, not the handler argument: without
    // it an enum strips "successfully" and fails later in V8.
    let result = HANDLER.set(&handler, || {
        GLOBALS.set(&Globals::new(), || {
            swc_ts_fast_strip::operate(&source_map, &handler, source, options)
        })
    });
    match result {
        Ok(TransformOutput { code, map }) => Ok(Output {
            code,
            source_map: map.map(String::into_bytes),
        }),
        Err(error) => {
            let text = diagnostics.describe(&source_map);
            let text = if text.is_empty() { error.message } else { text };
            if matches!(error.code, ErrorCode::UnsupportedSyntax) && !transform {
                Err(Failure::Unsupported(text))
            } else {
                Err(Failure::Invalid(text))
            }
        }
    }
}

fn invalid(url: &Url, text: &str) -> CodedError {
    CodedError::new(
        "SyntaxError",
        "ERR_INVALID_TYPESCRIPT_SYNTAX",
        format!("Cannot load {url}:\n{text}"),
    )
}

/// A diagnostic's message and where it points.
type Diagnostic = (String, Option<Span>);

/// Collects swc's diagnostics with their spans.
#[derive(Clone, Default)]
struct Diagnostics(Arc<Mutex<Vec<Diagnostic>>>);

impl Diagnostics {
    /// One `file:line:col: message` line per diagnostic, column 1-based.
    fn describe(&self, source_map: &SourceMap) -> String {
        let entries = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        entries
            .iter()
            .map(|(message, span)| match span {
                Some(span) => {
                    let loc = source_map.lookup_char_pos(span.lo);
                    format!(
                        "{}:{}:{}: {message}",
                        loc.file.name,
                        loc.line,
                        loc.col.0 + 1
                    )
                }
                None => message.clone(),
            })
            .collect::<Vec<_>>()
            .join("\n")
    }
}

impl Emitter for Diagnostics {
    fn emit(&mut self, builder: &mut DiagnosticBuilder<'_>) {
        let span = builder.span.primary_span();
        self.0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push((builder.message(), span));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn url() -> Url {
        Url::parse("file:///src/a.ts").unwrap()
    }

    #[test]
    fn strip_only_preserves_byte_length() {
        let source = "const x: number = 1;\nexport function f(a: string): void { return; }\n";
        let output = transpile(&url(), source.to_owned()).unwrap();
        assert_eq!(output.code.len(), source.len());
        assert!(output.source_map.is_none());
    }

    #[test]
    fn an_enum_falls_back_to_transform() {
        let output = transpile(&url(), "export enum E { A = 1 }\n".to_owned()).unwrap();
        assert!(!output.code.contains("enum"), "{}", output.code);
        assert!(output.source_map.is_some());
    }

    #[test]
    fn a_syntax_error_is_a_load_error_with_its_position() {
        let error = transpile(&url(), "const a = 1;\nconst = 2;\n".to_owned()).unwrap_err();
        assert_eq!(error.code(), "ERR_INVALID_TYPESCRIPT_SYNTAX");
        assert!(error.to_string().contains("file:///src/a.ts:2:"), "{error}");
    }

    #[test]
    fn a_decorator_is_a_syntax_error() {
        let error = transpile(&url(), "@dec\nclass A {}\n".to_owned()).unwrap_err();
        assert_eq!(error.code(), "ERR_INVALID_TYPESCRIPT_SYNTAX");
        assert!(error.to_string().contains("file:///src/a.ts:1:"), "{error}");
    }

    #[test]
    fn strip_diagnostics_are_captured() {
        let error = transpile(&url(), "module Legacy {}\n".to_owned()).unwrap_err();
        assert!(error.to_string().contains("file:///src/a.ts:1:"), "{error}");
    }

    fn nested(depth: usize) -> String {
        format!(
            "export const x = {}1{};\n",
            "(".repeat(depth),
            ")".repeat(depth)
        )
    }

    #[test]
    fn a_ts_file_nested_past_the_limit_is_a_load_error() {
        let error = transpile(&url(), nested(nesting::LIMIT + 1)).unwrap_err();
        assert_eq!(error.code(), "ERR_ENGINE_NESTING_TOO_DEEP");
    }

    /// On a thread with the JS thread's stack, where the loader runs swc.
    #[test]
    fn a_ts_file_nested_under_the_limit_strips_and_transforms() {
        std::thread::Builder::new()
            .stack_size(crate::platform::JS_THREAD_STACK)
            .spawn(|| {
                let source = nested(2_000);
                assert!(
                    transpile(&url(), source.clone())
                        .unwrap()
                        .source_map
                        .is_none()
                );
                let with_enum = format!("{source}export enum E {{ A = 1 }}\n");
                assert!(transpile(&url(), with_enum).unwrap().source_map.is_some());
            })
            .unwrap()
            .join()
            .unwrap();
    }
}
