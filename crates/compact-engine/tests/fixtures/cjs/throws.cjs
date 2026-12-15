exports.ok = 1;
exports.fail = () => {
  throw new Error('cjs boom');
};
