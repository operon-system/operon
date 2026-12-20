import assert from 'node:assert/strict';
import test from 'node:test';

import { assertPlanTagsFree, nextTagVersion, parseGitlinkSha } from '../releases.mjs';

test('nextTagVersion increments patch, minor, major from latest matching tag', () => {
  const tags = ['v1.2.4', 'v1.2.6', 'console-v5.8.1', 'console-v5.9.0-beta.1'];

  assert.deepEqual(nextTagVersion(tags, 'v', 'patch'), {
    latest: 'v1.2.6',
    next: 'v1.2.7',
  });
  assert.deepEqual(nextTagVersion(tags, 'v', 'minor'), {
    latest: 'v1.2.6',
    next: 'v1.3.0',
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

test('parseGitlinkSha extracts 40-char submodule hash', () => {
  const sha = 'a'.repeat(40);
  assert.equal(parseGitlinkSha(`160000 commit ${sha}\tconsole`), sha);
  assert.equal(parseGitlinkSha(''), null);
});

test('assertPlanTagsFree rejects local or remote duplicates before pushing any tag', () => {
  const plan = [
    { latest: 'v1.0.0', next: 'v1.0.1' },
    { latest: 'console-v5.0.0', next: 'console-v5.0.1' },
  ];
  assert.doesNotThrow(() => assertPlanTagsFree(plan, ['v1.0.0'], () => false));
  assert.throws(
    () => assertPlanTagsFree(plan, ['console-v5.0.1'], () => false),
    /already exists locally/,
  );
  assert.throws(
    () => assertPlanTagsFree(plan, [], (tag) => tag === 'console-v5.0.1'),
    /already exists on origin/,
  );
});
