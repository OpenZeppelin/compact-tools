// The `vitest` module specs import. Names compact-test does not support throw on call.
import { expect } from 'compact-test/internal/expect';
import {
  afterAll,
  afterEach,
  beforeAll,
  beforeEach,
  describe,
  it,
  test,
} from 'compact-test/internal/runner';
import { vi } from 'compact-test/internal/vi';

const ErrorCtor = Error;

function unsupported(name) {
  return () => {
    throw new ErrorCtor(`compact-test: ${name} is not supported`);
  };
}

const assert = unsupported('assert');
const assertType = unsupported('assertType');
const bench = unsupported('bench');
const chai = unsupported('chai');
const expectTypeOf = unsupported('expectTypeOf');
const inject = unsupported('inject');
const onTestFailed = unsupported('onTestFailed');
const onTestFinished = unsupported('onTestFinished');
const suite = unsupported('suite');

export {
  afterAll,
  afterEach,
  assert,
  assertType,
  beforeAll,
  beforeEach,
  bench,
  chai,
  describe,
  expect,
  expectTypeOf,
  inject,
  it,
  onTestFailed,
  onTestFinished,
  suite,
  test,
  vi,
};
