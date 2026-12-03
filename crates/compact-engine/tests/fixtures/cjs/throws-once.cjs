globalThis.throwsOnceRuns = (globalThis.throwsOnceRuns ?? 0) + 1;
if (globalThis.throwsOnceRuns === 1) {
  throw new Error('first run');
}
exports.ok = true;
