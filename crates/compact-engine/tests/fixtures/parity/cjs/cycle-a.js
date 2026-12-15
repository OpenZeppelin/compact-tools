exports.loaded = false;
const b = require('./cycle-b.js');
exports.bSawLoaded = b.sawLoaded;
exports.loaded = true;
