exports.load = () => import('./esm.mjs');
exports.where = () => ({ filename: __filename, dirname: __dirname });
