import crypto from 'node:crypto';
import { execFileSync, execSync, spawn } from 'node:child_process';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import { extractLocalStepsForSuite, extractRunnableJobs, scanGithubWorkflows } from './lib/github-workflow-schema.mjs';

const ROOT = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..');
const SSOT_DIR = process.env.DATA_DIR?.trim() || path.join(os.homedir(), '.operon');
const LOGS_DIR = path.join(SSOT_DIR, 'logs', 'ci');
const RUNS_DIR = path.join(LOGS_DIR, 'runs');
const HISTORY_PATH = path.join(RUNS_DIR, 'history.json');
const HISTORY_LOCK_PATH = path.join(RUNS_DIR, '.history.lock');
const MAX_RUN_HISTORY = 20;
const CACHE_PATH = path.join(LOGS_DIR, '.ci-cache.json');
const SCANNED_WORKFLOWS = scanGithubWorkflows(ROOT);

const SUITES = {
  core: {
    cwd: ROOT,
    steps: extractLocalStepsForSuite(SCANNED_WORKFLOWS, 'core') ?? [
      ['cargo fmt', 'cargo fmt --all -- --check'],
      ['cargo clippy', 'cargo clippy --workspace --all-targets -- -D warnings'],
      ['cargo test', 'cargo test --workspace --lib --bins --tests'],
    ],
  },
  console: {
    cwd: path.join(ROOT, 'console'),
    env: { CI: 'true', NO_COLOR: '1', TURBO_OUTPUT_LOGS: 'full' },
    steps: [
      ['lockfile:check', 'pnpm install --frozen-lockfile --lockfile-only --offline'],
      ...(extractLocalStepsForSuite(SCANNED_WORKFLOWS, 'console') ?? [
        ['release:check', 'pnpm release:check'],
        ['check:architecture', 'pnpm check:architecture'],
        ['check:circular', 'pnpm check:circular'],
        ['check:type', 'pnpm check:type'],
        ['lint', 'pnpm lint'],
        ['check:i18n', 'pnpm check:i18n'],
        ['test:unit', 'pnpm test:unit'],
        ['check:dep', 'pnpm check:dep'],
      ]),
      ['build:workbench', 'pnpm build:workbench'],
    ],
  },
  docker: {
    cwd: ROOT,
    steps: extractLocalStepsForSuite(SCANNED_WORKFLOWS, 'docker') ?? [
      ['docker compose', 'docker compose config -q'],
    ],
  },
  glossary: {
    cwd: ROOT,
    steps: [['check:glossary', 'node scripts/check-glossary.mjs']],
  },
  secrets: {
    cwd: ROOT,
    steps: [['check:secrets', 'node scripts/check-secrets.mjs']],
  },
  vscode: {
    cwd: path.join(ROOT, 'extensions', 'vscode'),
    steps: [
      ['vscode:sync', 'pnpm install --offline'],
      ['vscode:typecheck', 'pnpm typecheck'],
      ['vscode:build', 'pnpm build'],
      ['vscode:test', 'pnpm test'],
    ],
  },
};

const HELP = `Usage: node scripts/local-ci.mjs <secrets|glossary|core|console|vscode|docker|all|logs|scan> [--workflow <id> [--job <id>]] [--install] [--no-cache] [-h|--help]`;

function readHistory() {
  try {
    const parsed = JSON.parse(fs.readFileSync(HISTORY_PATH, 'utf8'));
    return {
      entries: Array.isArray(parsed.entries) ? parsed.entries : [],
      nextRunNumber: Number.isFinite(parsed.nextRunNumber) ? parsed.nextRunNumber : 1,
    };
  } catch {
    return { entries: [], nextRunNumber: 1 };
  }
}

function withHistoryLock(fn) {
  fs.mkdirSync(RUNS_DIR, { recursive: true });
  const deadline = Date.now() + 5000;
  let fd;
  while (true) {
    try {
      fd = fs.openSync(HISTORY_LOCK_PATH, 'wx');
      break;
    } catch (err) {
      if (err?.code !== 'EEXIST') throw err;
      try {
        const stat = fs.statSync(HISTORY_LOCK_PATH);
        if (Date.now() - stat.mtimeMs > 30000) {
          fs.rmSync(HISTORY_LOCK_PATH, { force: true });
          continue;
        }
      } catch {
        continue;
      }
      if (Date.now() >= deadline) {
        throw new Error('Timed out waiting for CI history lock');
      }
      const sleepBuf = new Int32Array(new SharedArrayBuffer(4));
      Atomics.wait(sleepBuf, 0, 0, 25);
    }
  }
  try {
    fs.closeSync(fd);
    return fn();
  } finally {
    fs.rmSync(HISTORY_LOCK_PATH, { force: true });
  }
}

function writeHistory(state) {
  fs.mkdirSync(RUNS_DIR, { recursive: true });
  while (state.entries.length > MAX_RUN_HISTORY) {
    const dropped = state.entries.pop();
    if (dropped?.logFile) {
      fs.rmSync(path.join(RUNS_DIR, dropped.logFile), { force: true });
    }
  }
  const serialized = `${JSON.stringify(state, null, 2)}\n`;
  const tmpPath = `${HISTORY_PATH}.tmp.${process.pid}`;
  fs.writeFileSync(tmpPath, serialized);
  const sleepBuf = new Int32Array(new SharedArrayBuffer(4));
  for (let attempt = 0; attempt < 5; attempt += 1) {
    try {
      fs.renameSync(tmpPath, HISTORY_PATH);
      return;
    } catch (err) {
      if (err?.code !== 'EPERM' && err?.code !== 'EBUSY') throw err;
      Atomics.wait(sleepBuf, 0, 0, 25);
    }
  }
  fs.writeFileSync(HISTORY_PATH, serialized);
  fs.rmSync(tmpPath, { force: true });
}

function summarizeRunLogMetrics(logPath) {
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

function createHistoryEntry(meta) {
  return withHistoryLock(() => {
    const state = readHistory();
    const runNumber = state.nextRunNumber;
    state.nextRunNumber += 1;
    const logFile = `run-${runNumber}.log`;
    const entry = {
      durationSeconds: null,
      finishedAt: null,
      gitRef: readGitMeta(),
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
    writeHistory(state);
    return { entry, logPath: path.join(RUNS_DIR, logFile) };
  });
}

function finalizeHistoryEntry(runId, status, durationSeconds, metrics) {
  withHistoryLock(() => {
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
    writeHistory(state);
  });
}

function parseFlag(args, flag) {
  const idx = args.indexOf(flag);
  return idx >= 0 && args[idx + 1] && !args[idx + 1].startsWith('-') ? args[idx + 1] : null;
}

function readGitMeta() {
  try {
    const branch = execSync('git rev-parse --abbrev-ref HEAD', { cwd: ROOT, encoding: 'utf8' }).trim();
    const sha = execSync('git rev-parse --short HEAD', { cwd: ROOT, encoding: 'utf8' }).trim();
    return `${branch} @ ${sha}`;
  } catch {
    return 'unknown';
  }
}

function hashFile(hash, filePath) {
  if (!fs.existsSync(filePath)) return hash.update('missing');
  return hash.update(fs.readFileSync(filePath));
}

function hashGitRepo(hash, repoDir, pathFilters = []) {
  hash.update(execFileSync('git', ['rev-parse', 'HEAD'], { cwd: repoDir, encoding: 'utf8' }));
  const filterArgs = pathFilters.length ? ['--', ...pathFilters] : [];
  hash.update(execFileSync('git', ['diff', 'HEAD', ...filterArgs], { cwd: repoDir, maxBuffer: 50 * 1024 * 1024 }));
  const untracked = execFileSync('git', ['ls-files', '--others', '--exclude-standard', '-z', ...filterArgs], { cwd: repoDir, encoding: 'utf8' });
  for (const rel of untracked.split('\0').filter(Boolean).sort()) {
    hash.update(rel);
    hashFile(hash, path.join(repoDir, rel));
  }
}

/** Compute deterministic fingerprint for a suite so unchanged subsystems hit cache cleanly. */
function suiteFingerprint(name, steps) {
  const hash = crypto.createHash('sha256');
  hash.update(name).update(JSON.stringify(steps));
  hashFile(hash, fileURLToPath(import.meta.url));
  try {
    if (name === 'core') {
      hashGitRepo(hash, ROOT, ['crates', 'Cargo.toml', 'Cargo.lock']);
      hash.update(execFileSync('rustc', ['--version'], { cwd: ROOT, encoding: 'utf8' }));
    } else if (name === 'console') {
      hashGitRepo(hash, path.join(ROOT, 'console'));
      const modYaml = path.join(ROOT, 'console', 'node_modules', '.modules.yaml');
      hash.update(fs.existsSync(modYaml) ? String(fs.statSync(modYaml).mtimeMs) : 'missing');
      hash.update(process.version);
    } else if (name === 'docker') {
      hashFile(hash, path.join(ROOT, 'docker-compose.yml'));
      hashFile(hash, path.join(ROOT, '.env'));
    } else if (name === 'glossary') {
      hashFile(hash, path.join(ROOT, 'GLOSSARY.json'));
      hashFile(hash, path.join(ROOT, 'scripts', 'check-glossary.mjs'));
      hashGitRepo(hash, path.join(ROOT, 'console'), [
        'apps/*/src/locales/langs/en-US/*.json',
        'packages/locales/src/langs/en-US/*.json',
      ]);
      hashGitRepo(hash, ROOT, [
        'docs/specs',
        'docs/README.md',
        'README.md',
        'CONSTRAINTS.md',
        'CONTRIBUTING.md',
        'AGENTS.md',
      ]);
    } else if (name === 'secrets') {
      hashFile(hash, path.join(ROOT, '.gitleaks.toml'));
      hashFile(hash, path.join(ROOT, '.gitleaksignore'));
      hashFile(hash, path.join(ROOT, 'scripts', 'check-secrets.mjs'));
      hashGitRepo(hash, ROOT);
    } else if (name === 'vscode') {
      hashGitRepo(hash, ROOT, ['extensions/vscode']);
      hashGitRepo(hash, path.join(ROOT, 'console'), ['packages/sdk']);
    }
    return hash.digest('hex');
  } catch {
    return null;
  }
}

function readCache() {
  try {
    return JSON.parse(fs.readFileSync(CACHE_PATH, 'utf8'));
  } catch {
    return {};
  }
}

function writeCache(name, fp) {
  if (!fp) return;
  fs.mkdirSync(LOGS_DIR, { recursive: true });
  const cache = readCache();
  cache[name] = { hash: fp, at: new Date().toISOString() };
  fs.writeFileSync(CACHE_PATH, `${JSON.stringify(cache, null, 2)}\n`);
}

function clearCache(name) {
  const cache = readCache();
  if (!(name in cache)) return;
  delete cache[name];
  fs.writeFileSync(CACHE_PATH, `${JSON.stringify(cache, null, 2)}\n`);
}

function runStep(name, command, cwd, env, logStream, runStream) {
  const startedAt = Date.now();
  const banner = `\n> [${name}] (${new Date(startedAt).toISOString()}) ${command}\n`;
  process.stdout.write(banner);
  logStream.write(banner);
  runStream?.write(banner);
  return new Promise((resolve) => {
    const child = spawn(command, { cwd, env: { ...process.env, ...env }, shell: true, stdio: ['ignore', 'pipe', 'pipe'], windowsHide: true });
    child.stdout.on('data', (c) => { process.stdout.write(c); logStream.write(c); runStream?.write(c); });
    child.stderr.on('data', (c) => { process.stderr.write(c); logStream.write(c); runStream?.write(c); });
    child.on('error', (err) => {
      process.stderr.write(`${err.message}\n`);
      logStream.write(`${err.message}\n`);
      runStream?.write(`${err.message}\n`);
      resolve({ name, code: 1, seconds: (Date.now() - startedAt) / 1000 });
    });
    child.on('close', (code) => resolve({ name, code: code ?? 1, seconds: (Date.now() - startedAt) / 1000 }));
  });
}

async function runSuite(name, steps, cwd, env, useCache, runStream) {
  const logPath = path.join(LOGS_DIR, `ci-${name}.log`);
  const relLog = logPath;
  const fp = suiteFingerprint(name, steps);
  const cached = useCache && fp ? readCache()[name] : null;
  if (cached && cached.hash === fp) {
    const msg = `=== local-ci: ${name} [CACHE HIT] (unchanged since ${cached.at}, --no-cache to force) ===\n`;
    process.stdout.write(msg);
    runStream?.write(msg);
    return { name, code: 0, seconds: 0, cached: true, logPath: relLog };
  }

  fs.mkdirSync(LOGS_DIR, { recursive: true });
  const logStream = fs.createWriteStream(logPath, { encoding: 'utf8' });
  const header = `=== local-ci: ${name} (${new Date().toISOString()}, ${readGitMeta()}) ===\n`;
  process.stdout.write(header);
  logStream.write(header);
  runStream?.write(header);

  const results = [];
  let failedCode = 0;
  for (const [step, command] of steps) {
    const res = await runStep(step, command, cwd, env, logStream, runStream);
    results.push(res);
    if (res.code !== 0) { failedCode = res.code; break; }
  }

  const total = results.reduce((s, r) => s + r.seconds, 0);
  const summary = `\n--- Summary: ${name} (${total.toFixed(1)}s) ---\n` +
    results.map((r) => `[${r.code === 0 ? 'PASS' : `FAIL ${r.code}`}] ${r.name} (${r.seconds.toFixed(1)}s)`).join('\n') + '\n';
  process.stdout.write(summary);
  logStream.write(summary);
  runStream?.write(summary);
  await new Promise((r) => logStream.end(r));

  if (failedCode === 0) writeCache(name, fp);
  else clearCache(name);
  return { name, code: failedCode, seconds: total, cached: false, logPath: relLog };
}

function showLogs() {
  if (!fs.existsSync(LOGS_DIR)) return console.log(`No CI logs directory at ${LOGS_DIR}.`);
  const files = fs.readdirSync(LOGS_DIR).filter((f) => /^ci-.*\.log$/.test(f)).sort();
  if (!files.length) return console.log('No ci-*.log files found.');
  for (const file of files) {
    const lines = fs.readFileSync(path.join(LOGS_DIR, file), 'utf8').split(/\r?\n/);
    const idx = lines.findIndex((l) => l.startsWith('--- Summary:'));
    console.log(`\n=== ${file} ===`);
    if (lines[0]) console.log(lines[0]);
    for (const line of (idx >= 0 ? lines.slice(idx) : lines.slice(-8)).filter(Boolean)) console.log(line);
  }
}

async function main() {
  const args = process.argv.slice(2);
  if (args.includes('--help') || args.includes('-h')) return console.log(HELP);

  const workflowFlag = parseFlag(args, '--workflow');
  const jobFlag = parseFlag(args, '--job');
  const target = args.find((a) => !a.startsWith('-') && a !== workflowFlag && a !== jobFlag);

  if (target === 'logs') return showLogs();
  if (target === 'scan') {
    console.log(JSON.stringify(SCANNED_WORKFLOWS, null, 2));
    return;
  }

  const withInstall = args.includes('--install');
  const useCache = !args.includes('--no-cache') && !withInstall;

  let executionPlan = [];
  let meta = { jobId: jobFlag, target: target || 'all', title: 'All workflows', workflowId: workflowFlag };

  if (workflowFlag) {
    const wf = SCANNED_WORKFLOWS.find((w) => w.id === workflowFlag);
    if (!wf) {
      console.error(`Unknown workflow: ${workflowFlag}`);
      process.exit(2);
    }
    const jobs = extractRunnableJobs(wf, jobFlag);
    const mappedFallbackJobs = wf.jobs
      .filter((j) => (!jobFlag || j.id === jobFlag) && j.localSuite && SUITES[j.localSuite])
      .filter((j) => !jobs.some((rj) => rj.id === j.id))
      .map((j) => ({
        cwdRel: j.workingDirectory ?? null,
        id: j.id,
        localSuite: j.localSuite,
        name: j.name,
        steps: SUITES[j.localSuite].steps,
      }));
    const allJobs = [...jobs, ...mappedFallbackJobs];
    if (allJobs.length === 0) {
      console.error(`No locally runnable jobs in workflow: ${workflowFlag}`);
      process.exit(2);
    }
    meta = {
      jobId: jobFlag,
      target: allJobs.length === 1 && allJobs[0].localSuite ? allJobs[0].localSuite : wf.id,
      title: jobFlag ? `${wf.name} (${jobFlag})` : wf.name,
      workflowId: wf.id,
    };
    executionPlan = allJobs.map((job) => {
      const suiteKey = job.localSuite || job.id;
      const baseSuite = SUITES[suiteKey];
      return {
        cwd: baseSuite?.cwd ?? (job.cwdRel ? path.join(ROOT, job.cwdRel) : ROOT),
        env: baseSuite?.env ?? (job.cwdRel === 'console' ? SUITES.console.env : undefined),
        name: suiteKey,
        steps: baseSuite?.steps ?? job.steps,
      };
    });
  } else {
    const valid = [...Object.keys(SUITES), 'all'];
    if (!target || !valid.includes(target)) {
      console.error(HELP);
      process.exit(2);
    }
    const queue = target === 'all' ? ['secrets', 'glossary', 'core', 'console', 'vscode', 'docker'] : [target];
    const matchedWf = target === 'all'
      ? null
      : SCANNED_WORKFLOWS.find((w) => w.id === target || w.jobs.some((j) => j.localSuite === target));
    const matchedJob = matchedWf?.jobs.find((j) => j.localSuite === target);
    meta = {
      jobId: matchedJob?.id ?? null,
      target,
      title: matchedJob ? `${matchedWf.name} · ${matchedJob.name}` : (target === 'all' ? 'All Verification Workflows' : target),
      workflowId: matchedWf?.id ?? null,
    };
    executionPlan = queue.map((name) => {
      const suite = SUITES[name];
      const steps = name === 'console' && withInstall
        ? [['pnpm install', 'pnpm install --frozen-lockfile'], ...suite.steps.filter(([label]) => label !== 'lockfile:check')]
        : suite.steps;
      return { cwd: suite.cwd, env: suite.env, name, steps };
    });
  }

  const { entry, logPath } = createHistoryEntry(meta);
  const runStream = fs.createWriteStream(logPath, { encoding: 'utf8' });

  const results = [];
  for (const job of executionPlan) {
    results.push(await runSuite(job.name, job.steps, job.cwd, job.env, useCache, runStream));
  }

  await new Promise((r) => runStream.end(r));
  const totalAll = results.reduce((s, r) => s + r.seconds, 0);
  const fail = results.find((r) => r.code !== 0);
  finalizeHistoryEntry(
    entry.runId,
    fail ? 'fail' : 'pass',
    totalAll,
    summarizeRunLogMetrics(logPath),
  );

  if (executionPlan.length > 1) {
    console.log(`\n=== local-ci: ${meta.target} (${totalAll.toFixed(1)}s) ===`);
    for (const r of results) {
      const status = r.code !== 0 ? `FAIL ${r.code}` : (r.cached ? 'CACHE' : 'PASS');
      console.log(`[${status}] ${r.name} (${r.seconds.toFixed(1)}s) -> ${r.logPath}`);
    }
  }
  process.exit(fail ? fail.code : 0);
}

main();
