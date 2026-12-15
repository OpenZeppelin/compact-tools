# compact-toolchain

Compiler-spawning code shared by the Compact tools. Not published: it builds into the
binaries of [`compact-build`](../compact-build), [`compact-mock`](../compact-mock) and
[`compact-lint`](../compact-lint).

| Module | Holds |
|---|---|
| `command` | The `compact` binary name, `SKIP_ZK`, and `compact compile` argv. |
| `pty` | One compile under a 500 by 200 pty, with `TERM=xterm-256color` and without `NO_COLOR`: compactc prints its circuit rows only to a terminal. |
| `transcript` | Cleans pty output and parses the `circuit "<name>" (k=<n>, rows=<n>)` rows. |
| `circuit_info` | Reads and writes `circuit-info.json`. |
| `glob` | The `compact-compiler` file glob: `*` spans `/`, `?` is one character, the rest is literal. |

## Tests

```sh
cargo test -p compact-toolchain
```
