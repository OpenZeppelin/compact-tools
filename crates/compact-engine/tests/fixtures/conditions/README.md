# Conditions fixture

`#which` resolves to `custom.mjs` under the `custom` condition and to `default.mjs`
otherwise. `tests/threads.rs` resolves it on two threads at once, one runtime with the
condition and one without.
