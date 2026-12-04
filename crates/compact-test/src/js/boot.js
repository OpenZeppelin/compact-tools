// Main code of each file's runtime. Its static imports evaluate every internal module, so
// the runner captures its intrinsics before any spec code runs.
import 'compact-test/internal/equals';
import 'compact-test/internal/expect';
import 'compact-test/internal/format';
import {
  begin,
  finish,
  loadFailed,
  run as runTree,
} from 'compact-test/internal/runner';
import 'compact-test/internal/vi';
import 'vitest';

/** Loads the spec at `url` and sends its plan, or its load error. */
export async function collect(url, options) {
  try {
    begin(options);
    await import(url);
  } catch (error) {
    loadFailed(error);
    return;
  }
  finish();
}

/** Runs every collected test. */
export function run() {
  return runTree();
}
