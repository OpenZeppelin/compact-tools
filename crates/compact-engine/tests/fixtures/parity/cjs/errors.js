// The code each failing `require` throws.
const code = (specifier) => {
  try {
    require(specifier);
    return 'loaded';
  } catch (error) {
    return [specifier, error.code];
  }
};

module.exports = [
  code('./nope'),
  code('../lib/nope.js'),
  code('nope-package'),
  code('dep/missing.js'),
  code('@scope/pkg/missing'),
  code('looped/loop.js'),
  code('node:nope'),
  code('#nope'),
];
