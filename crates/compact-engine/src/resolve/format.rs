//! How a resolved file loads, by its extension and the nearest `package.json` `type`.

use std::path::Path;

use crate::error::CodedError;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Format {
    Esm,
    CommonJs,
    Json,
    Wasm,
    /// `.ts` and `.mts`, always loaded as ES modules.
    TypeScript,
}

impl Format {
    /// The format of `path` when imported. `is_module` reports whether the nearest
    /// `package.json` says `"type": "module"`; it is asked only for `.js` and
    /// extensionless files.
    ///
    /// # Errors
    /// `ERR_UNKNOWN_FILE_EXTENSION` naming the file: for `.cts`, `.tsx`, `.node` and
    /// declaration files, which the engine never loads, and for any other extension.
    pub(crate) fn of(
        path: &Path,
        is_module: impl FnOnce() -> Result<bool, CodedError>,
    ) -> Result<Self, CodedError> {
        let name = path
            .file_name()
            .map(|name| name.to_string_lossy())
            .unwrap_or_default();
        if [".d.ts", ".d.mts", ".d.cts"]
            .iter()
            .any(|suffix| name.ends_with(suffix))
        {
            return Err(unsupported(path, "a TypeScript declaration file"));
        }
        match path.extension().and_then(|extension| extension.to_str()) {
            Some("mjs") => Ok(Self::Esm),
            Some("cjs") => Ok(Self::CommonJs),
            Some("js") => Ok(if is_module()? {
                Self::Esm
            } else {
                Self::CommonJs
            }),
            Some("json") => Ok(Self::Json),
            Some("wasm") => Ok(Self::Wasm),
            Some("ts" | "mts") => Ok(Self::TypeScript),
            Some("cts") => Err(unsupported(path, "CommonJS TypeScript")),
            Some("tsx") => Err(unsupported(path, "TSX")),
            Some("node") => Err(unsupported(path, "a native addon")),
            None if !is_module()? => Ok(Self::CommonJs),
            _ => Err(CodedError::new(
                "TypeError",
                "ERR_UNKNOWN_FILE_EXTENSION",
                format!(
                    "Unknown file extension \"{}\" for {}",
                    path.extension()
                        .map(|extension| format!(".{}", extension.to_string_lossy()))
                        .unwrap_or_default(),
                    path.display()
                ),
            )),
        }
    }
}

fn unsupported(path: &Path, what: &str) -> CodedError {
    CodedError::new(
        "TypeError",
        "ERR_UNKNOWN_FILE_EXTENSION",
        format!("compact-engine does not load {what}: {}", path.display()),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn format(name: &str, is_module: bool) -> Result<Format, String> {
        Format::of(Path::new(name), || Ok(is_module)).map_err(|error| error.to_string())
    }

    #[test]
    fn format_follows_extension_and_package_type() {
        for (name, is_module, expected) in [
            ("/a.mjs", false, Format::Esm),
            ("/a.cjs", true, Format::CommonJs),
            ("/a.js", true, Format::Esm),
            ("/a.js", false, Format::CommonJs),
            ("/a.json", true, Format::Json),
            ("/a.wasm", false, Format::Wasm),
            ("/a.ts", false, Format::TypeScript),
            ("/a.mts", false, Format::TypeScript),
            ("/bin/a", false, Format::CommonJs),
        ] {
            assert_eq!(format(name, is_module), Ok(expected), "{name}");
        }
    }

    #[test]
    fn unloadable_files_are_refused_by_name() {
        for (name, text) in [
            (
                "/a.cts",
                "compact-engine does not load CommonJS TypeScript: /a.cts",
            ),
            ("/a.tsx", "compact-engine does not load TSX: /a.tsx"),
            (
                "/a.node",
                "compact-engine does not load a native addon: /a.node",
            ),
            (
                "/a.d.ts",
                "compact-engine does not load a TypeScript declaration file: /a.d.ts",
            ),
            ("/a.txt", "Unknown file extension \".txt\" for /a.txt"),
            ("/bin/a", "Unknown file extension \"\" for /bin/a"),
        ] {
            assert_eq!(format(name, true), Err(text.to_owned()), "{name}");
        }
    }
}
