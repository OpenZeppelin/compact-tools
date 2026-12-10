#!/usr/bin/env node
exports.fail = () => {
  throw new Error('shebang boom');
};
