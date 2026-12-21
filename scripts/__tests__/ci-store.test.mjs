import assert from 'node:assert/strict';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import test from 'node:test';
import { createCiStore, readFailureTail, summarizeRunLogMetrics } from '../lib/ci-store.mjs';

test('createCiStore tracks history, cache, and log metrics inside injected logsDir', async () => {
  const tmpDir = fs.mkdtempSync(path.join(os.tmpdir(), 'operon-ci-store-'));
  try {
    const store = createCiStore({ logsDir: tmpDir });
    const { entry, logPath } = await store.createHistoryEntry(
      { target: 'core', title: 'Core Check' },
      'main @ abc1234',
    );
    fs.writeFileSync(
      logPath,
      '=== local-ci: core ===\nwarning: unused var\nerror: failed test\nFAIL suite\n',
      'utf8',
    );

    const metrics = summarizeRunLogMetrics(logPath);
    assert.deepEqual(metrics, { jobsCount: 1, errorCount: 2, warnCount: 1 });
    assert.equal(readFailureTail(logPath, 2).length, 2);

    await store.finalizeHistoryEntry(entry.runId, 'fail', 4.2, metrics);
    const history = store.readHistory();
    assert.equal(history.entries[0].status, 'fail');
    assert.equal(history.entries[0].errorCount, 2);

    await Promise.all([
      store.writeCache('core', 'hash-1'),
      store.writeCache('console', 'hash-2'),
    ]);
    assert.equal(store.readCache().core.hash, 'hash-1');
    assert.equal(store.readCache().console.hash, 'hash-2');
    await store.clearCache('core');
    assert.equal(store.readCache().core, undefined);
    assert.equal(store.readCache().console.hash, 'hash-2');
  } finally {
    fs.rmSync(tmpDir, { recursive: true, force: true });
  }
});
