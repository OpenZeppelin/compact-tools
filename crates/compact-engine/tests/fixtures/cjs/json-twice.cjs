const first = require('./data.json');
const second = require('./data');
module.exports = { same: first === second, value: first.value };
