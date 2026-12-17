import crypto from 'node:crypto';
import fs from 'node:fs';
import path from 'node:path';
import { delay, resolveOperonHome } from './exec.mjs';

const MAX_RUN_HISTORY = 20;

/**
 * Parse error/warning/job counts from a local-ci run log file.
 */
export function summarizeRunLogMetrics(logPath) {
  try {
    const lines = fs.readFileSync(logPath, 'utf8').split(/\r?\n/);
    let jobsCount = 0;
    let errorCount = 0;
    let warnCount = 0;
    for (const rawLine of lines) {
      const t = rawLine.trimStart();
      if (t.startsWith('=== local-ci:')) {
        jobsCount += 1;
      } else if (
        t.startsWith('error:') ||
        t.startsWith('error[') ||
        t.startsWith('FAIL ') ||
        t.startsWith('[FAIL ') ||
        t.startsWith('TypeError:')
      ) {
        errorCount += 1;
      } else if (t.startsWith('warning:') || t.startsWith('warning[')) {
        warnCount += 1;
      }
    }
    return { jobsCount: Math.max(jobsCount, 1), errorCount, warnCount };
  } catch {
    return { jobsCount: 0, errorCount: 0, warnCount: 0 };
  }
}

export function readFailureTail(logPath, limit = 14) {
  try {
    const lines = fs.readFileSync(logPath, 'utf8').split(/\r?\n/).filter((l) => l.trim());
    return lines.slice(-limit);
  } catch {
    return [];
  }
}

/**
 * Create an isolated persistence store for local-ci history, lock, and suite cache.
 */
export function createCiStore({ logsDir = path.join(resolveOperonHome(), 'logs', 'ci') } = {}) {
  const runsDir = path.join(logsDir, 'runs');
  const historyPath = path.join(runsDir, 'history.json');
  const historyLockPath = path.join(runsDir, '.history.lock');
  const cachePath = path.join(logsDir, '.ci-cache.json');

  function readHistory() {
    try {
      const parsed = JSON.parse(fs.readFileSync(historyPath, 'utf8'));
      return {
        entries: Array.isArray(parsed.entries) ? parsed.entries : [],
        nextRunNumber: Number.isFinite(parsed.nextRunNumber) ? parsed.nextRunNumber : 1,
      };
    } catch {
      return { entries: [], nextRunNumber: 1 };
    }
  }

  async function withHistoryLock(fn) {
    fs.mkdirSync(runsDir, { recursive: true });
    const deadline = Date.now() + 5000;
    let fd;
    while (true) {
      try {
        fd = fs.openSync(historyLockPath, 'wx');
        break;
      } catch (err) {
        if (err?.code !== 'EEXIST') throw err;
        try {
          const stat = fs.statSync(historyLockPath);
          if (Date.now() - stat.mtimeMs > 30000) {
            fs.rmSync(historyLockPath, { force: true });
            continue;
          }
        } catch {
          continue;
        }
        if (Date.now() >= deadline) {
          throw new Error('Timed out waiting for CI history lock');
        }
        await delay(25);
      }
    }
    try {
      fs.closeSync(fd);
      return await fn();
    } finally {
      fs.rmSync(historyLockPath, { force: true });
    }
  }

  async function writeHistory(state) {
    fs.mkdirSync(runsDir, { recursive: true });
    while (state.entries.length > MAX_RUN_HISTORY) {
      const dropped = state.entries.pop();
      if (dropped?.logFile) {
        fs.rmSync(path.join(runsDir, dropped.logFile), { force: true });
      }
    }
    const serialized = `${JSON.stringify(state, null, 2)}\n`;
    const tmpPath = `${historyPath}.tmp.${process.pid}`;
    fs.writeFileSync(tmpPath, serialized);
    for (let attempt = 0; attempt < 5; attempt += 1) {
      try {
        fs.renameSync(tmpPath, historyPath);
        return;
      } catch (err) {
        if (err?.code !== 'EPERM' && err?.code !== 'EBUSY') throw err;
        await delay(25);
      }
    }
    fs.writeFileSync(historyPath, serialized);
    fs.rmSync(tmpPath, { force: true });
  }

  function createHistoryEntry(meta, gitRef) {
    return withHistoryLock(async () => {
      const state = readHistory();
      const runNumber = state.nextRunNumber;
      state.nextRunNumber += 1;
      const logFile = `run-${runNumber}.log`;
      const entry = {
        durationSeconds: null,
        finishedAt: null,
        gitRef,
        jobId: meta.jobId ?? null,
        logFile,
        runId: process.env.OPERON_RUN_ID?.trim() || crypto.randomUUID(),
        runNumber,
        startedAt: new Date().toISOString(),
        status: 'running',
        target: meta.target,
        title: meta.title,
        workflowId: meta.workflowId ?? null,
      };
      state.entries.unshift(entry);
      await writeHistory(state);
      return { entry, logPath: path.join(runsDir, logFile) };
    });
  }

  function finalizeHistoryEntry(runId, status, durationSeconds, metrics) {
    return withHistoryLock(async () => {
      const state = readHistory();
      const target = state.entries.find((e) => e.runId === runId);
      if (!target) return;
      target.status = status;
      target.finishedAt = new Date().toISOString();
      target.durationSeconds = Number(durationSeconds.toFixed(1));
      if (metrics) {
        target.jobsCount = metrics.jobsCount;
        target.errorCount = metrics.errorCount;
        target.warnCount = metrics.warnCount;
      }
      await writeHistory(state);
    });
  }

  function readCache() {
    try {
      return JSON.parse(fs.readFileSync(cachePath, 'utf8'));
    } catch {
      return {};
    }
  }

  function writeCache(name, fp) {
    if (!fp) return;
    fs.mkdirSync(logsDir, { recursive: true });
    const cache = readCache();
    cache[name] = { hash: fp, at: new Date().toISOString() };
    fs.writeFileSync(cachePath, `${JSON.stringify(cache, null, 2)}\n`);
  }

  function clearCache(name) {
    const cache = readCache();
    if (!(name in cache)) return;
    delete cache[name];
    fs.writeFileSync(cachePath, `${JSON.stringify(cache, null, 2)}\n`);
  }

  function listLogFiles() {
    if (!fs.existsSync(logsDir)) return [];
    return fs.readdirSync(logsDir).filter((f) => /^ci-.*\.log$/.test(f)).sort();
  }

  return {
    logsDir,
    readHistory,
    createHistoryEntry,
    finalizeHistoryEntry,
    readCache,
    writeCache,
    clearCache,
    listLogFiles,
  };
}
