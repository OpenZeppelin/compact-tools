// A 0.21.0-runtime contract under the 0.16.0 runtime: the import itself throws.
try {
  await import('./contract/index.js');
  console.log(JSON.stringify({ step: 'mismatch', value: 'no error' }));
} catch (error) {
  console.log(
    JSON.stringify({
      step: 'mismatch',
      value: `${error.name}: ${error.message}`,
    }),
  );
}
