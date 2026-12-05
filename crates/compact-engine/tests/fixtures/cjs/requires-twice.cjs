let first;
try {
  require('./throws-once.cjs');
} catch (error) {
  first = error.message;
}
const second = require('./throws-once.cjs');
module.exports = { first, second, runs: globalThis.throwsOnceRuns };
