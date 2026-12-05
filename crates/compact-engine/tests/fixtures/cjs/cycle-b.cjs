const a = require('./cycle-a.cjs');
exports.sawLoaded = a.loaded;
