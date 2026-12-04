queueMicrotask(() => {
  throw new Error('micro');
});
await 0;
