export const notAFunction = 1;

export function add(a, b) {
  return a + b;
}

export async function doubleLater(value) {
  await null;
  return value * 2;
}

export function tail(view) {
  return view.subarray(1);
}

export function describe(value) {
  return { type: typeof value, json: JSON.stringify(value) };
}

export function never() {
  return new Promise(() => {});
}

export function rejects() {
  return Promise.reject(new Error('rejected'));
}

export function throws() {
  throw new TypeError('thrown');
}

export function leaveTimer() {
  globalThis.timerRan = false;
  globalThis.testTimeout(() => {
    globalThis.timerRan = true;
  }, 20);
  return 'returned';
}

export async function resolvesWithStrayRejection() {
  Promise.reject(new Error('stray'));
  return 1;
}

export function rejectsLater() {
  Promise.reject(new Error('late'));
  return 'sync';
}
