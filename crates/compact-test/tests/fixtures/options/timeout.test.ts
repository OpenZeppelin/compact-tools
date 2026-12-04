import { describe, it } from 'vitest';

describe('timeouts', { timeout: 200 }, () => {
  it('takes an options object', { timeout: 100 }, () => {});
  it('takes options last', () => {}, { timeout: 100 });
});
