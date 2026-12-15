// Imported first by every main.mjs, so the count covers the runtime's own module setup.
const getRandomValues = crypto.getRandomValues.bind(crypto);
globalThis.randomCalls = 0;
crypto.getRandomValues = (array) => {
  globalThis.randomCalls += 1;
  return getRandomValues(array);
};
