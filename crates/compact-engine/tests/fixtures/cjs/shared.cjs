exports.count = 0;
exports.bump = () => {
  exports.count += 1;
  return exports.count;
};
