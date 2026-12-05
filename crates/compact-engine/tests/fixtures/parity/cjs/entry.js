const path = require('node:path');

exports.sugar = require('sugar').condition;
exports.json = require('../data.json').value;
exports.jsonCached = require('../data.json') === require('../data');
exports.leaf = require('./reexport').leaf;
exports.builtin = typeof path.join;
exports.directory = require('./nested').name;
exports.utf8 = require('utf8bad/cjs.cjs').charCodeAt(0);
exports.leafModule = require('./leaf.js');
