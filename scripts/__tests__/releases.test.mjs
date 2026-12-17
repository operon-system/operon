import assert from 'node:assert/strict';
import test from 'node:test';

import { nextTagVersion } from '../releases.mjs';

test('nextTagVersion increments patch, minor, major from latest matching tag', () => {
  const tags = ['core-v1.2.4', 'core-v1.2.6', 'console-v5.8.1', 'console-v5.9.0-beta.1'];

  assert.deepEqual(nextTagVersion(tags, 'core-v', 'patch'), {
    latest: 'core-v1.2.6',
    next: 'core-v1.2.7',
  });
  assert.deepEqual(nextTagVersion(tags, 'core-v', 'minor'), {
    latest: 'core-v1.2.6',
    next: 'core-v1.3.0',
  });
  assert.deepEqual(nextTagVersion(tags, 'console-v', 'patch'), {
    latest: 'console-v5.9.0-beta.1',
    next: 'console-v5.9.1',
  });
  assert.deepEqual(nextTagVersion(['console-v5.8.1'], 'console-v', 'patch'), {
    latest: 'console-v5.8.1',
    next: 'console-v5.8.2',
  });
});
