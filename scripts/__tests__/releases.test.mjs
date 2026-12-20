import assert from 'node:assert/strict';
import test from 'node:test';

import { assertPlanTagsFree, nextTagVersion, parseGitlinkSha } from '../releases.mjs';

test('nextTagVersion increments patch, minor, major from latest matching tag', () => {
  const tags = ['cli-v0.1.4', 'cli-v0.1.6', 'console-v5.8.1', 'console-v5.9.0-beta.1'];

  assert.deepEqual(nextTagVersion(tags, 'cli-v', 'patch'), {
    latest: 'cli-v0.1.6',
    next: 'cli-v0.1.7',
  });
  assert.deepEqual(nextTagVersion(tags, 'cli-v', 'minor'), {
    latest: 'cli-v0.1.6',
    next: 'cli-v0.2.0',
  });
  // Legacy core-v tags must never be offered as the next cli-v version.
  assert.deepEqual(nextTagVersion(['core-v1.2.10'], 'cli-v', 'patch'), {
    latest: null,
    next: 'cli-v0.0.1',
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
    { latest: 'cli-v0.1.0', next: 'cli-v0.1.1' },
    { latest: 'console-v0.1.0', next: 'console-v0.1.1' },
  ];
  assert.doesNotThrow(() => assertPlanTagsFree(plan, ['cli-v0.1.0'], () => false));
  assert.throws(
    () => assertPlanTagsFree(plan, ['console-v0.1.1'], () => false),
    /already exists locally/,
  );
  assert.throws(
    () => assertPlanTagsFree(plan, [], (tag) => tag === 'console-v0.1.1'),
    /already exists on origin/,
  );
});
