const specifiers = [
  'compact-simulate/internal/index.ts',
  'engine:compact-simulate/internal/index.ts',
];
const messages = [];
for (const specifier of specifiers) {
  try {
    require(specifier);
    messages.push('loaded');
  } catch (error) {
    messages.push(error.message);
  }
}
module.exports = messages;
