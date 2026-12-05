let message = 'loaded';
try {
  require('./src/data.json');
} catch (error) {
  message = error.message;
}
module.exports = message;
