#!/usr/bin/env node
import crypto from 'node:crypto';
import { execFileSync, spawn, spawnSync } from 'node:child_process';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import {
  GLOSSARY_EXTRA_DOC_PATHS,
  GLOSSARY_LOCALE_GLOBS,
  GLOSSARY_ROOT_DOCS,
} from './check-glossary.mjs';
import { createCiStore, readFailureTail, summarizeRunLogMetrics } from './lib/ci-store.mjs';
import {
  animateBanner,
  badgeHeader,
  formatDuration,
  isInteractiveTTY,
  isMain,
  outroSummary,
  palette,
  parseCliArgs,
  promptSelect,
  renderTable,
  stepLine,
} from './lib/cli-ui.mjs';
import { ROOT, gitRun, runCmdSync } from './lib/exec.mjs';
import { extractLocalStepsForSuite, extractRunnableJobs, scanGithubWorkflows } from './lib/github-workflow-schema.mjs';

const HELP =
  'Usage: node scripts/local-ci.mjs <secrets|glossary|core|console|vscode|docker|all|logs|scan> [--workflow <id> [--job <id>]] [--install] [--no-cache] [--fast|--changed] [--serial|--jobs <n>] [--stop-gateway] [-h|--help]';

const GB = 1024 ** 3;
const PARALLEL_CONSOLE_GUARD_PATTERNS = [
  'release:check',
  'check:architecture',
  'check:circular',
  'check:i18n',
];

function isParallelGuardStep([label, cmd = '']) {
  return PARALLEL_CONSOLE_GUARD_PATTERNS.some((key) => label === key || cmd.includes(key));
}

export function resolveSuiteConcurrency({
  requestedJobs = null,
  serial = false,
  cores = os.availableParallelism(),
  totalMemBytes = os.totalmem(),
} = {}) {
  if (serial || cores <= 4 || totalMemBytes < 8 * GB) {
    return 1;
  }
  if (requestedJobs !== null && requestedJobs !== undefined) {
    const n = Number.parseInt(String(requestedJobs), 10);
    if (Number.isFinite(n) && n > 0) {
      return Math.min(6, n);
    }
  }
  return Math.min(4, Math.max(2, Math.floor(cores / 4)));
}

function stepPriority(step) {
  const [label, cmd = ''] = step;
  if (label === 'lockfile:check' || cmd.includes('pnpm install')) return 0;
  if (isParallelGuardStep(step)) return 1;
  if (label === 'lint' || cmd === 'pnpm lint') return 2;
  if (label === 'check:type' || cmd.includes('check:type')) return 3;
  if (label === 'check:dep' || label === 'Dependency declarations' || cmd.includes('check:dep')) return 4;
  if (label === 'test:unit' || cmd.includes('test:unit')) return 4;
  if (label === 'build:workbench' || cmd.includes('build:workbench')) return 5;
  return 3;
}

/** Order console checks fail-fast: lockfile -> parallel fast guards -> lint -> heavy typecheck/unit/build. */
export function orderConsoleSteps(steps, { fast = false } = {}) {
  const filtered = fast
    ? steps.filter(([label, cmd = '']) => label !== 'build:workbench' && !cmd.includes('build:workbench'))
    : [...steps];
  return filtered.toSorted((a, b) => stepPriority(a) - stepPriority(b));
}

export function findLockedTargetProcesses({ rootDir = ROOT, platform = process.platform } = {}) {
  if (platform !== 'win32') return [];
  const targetPrefix = path.resolve(rootDir, 'target').toLowerCase();
  const cmd =
    "Get-Process | Where-Object { $_.Path } | ForEach-Object { \"$($_.Id)|$($_.ProcessName)|$($_.Path)\" }";
  const res = spawnSync('powershell', ['-NoProfile', '-Command', cmd], {
    encoding: 'utf8',
    windowsHide: true,
  });
  if (res.status !== 0 || !res.stdout) return [];

  const matches = [];
  for (const rawLine of res.stdout.split(/\r?\n/)) {
    const line = rawLine.trim();
    if (!line) continue;
    const [pidText, name, ...rest] = line.split('|');
    const procPath = rest.join('|');
    if (procPath && procPath.toLowerCase().startsWith(targetPrefix)) {
      matches.push({ name, path: procPath, pid: Number.parseInt(pidText, 10) });
    }
  }
  return matches.filter((m) => Number.isFinite(m.pid));
}

function handleLockedTargetBinaries({ stopGateway = false, logStream, buffered }) {
  const locked = findLockedTargetProcesses();
  if (locked.length === 0) return { ok: true, message: '' };

  if (stopGateway) {
    for (const proc of locked) {
      spawnSync('powershell', ['-NoProfile', '-Command', `Stop-Process -Id ${proc.pid} -Force`], {
        windowsHide: true,
      });
    }
    const note = `[pre-flight] Stopped ${locked.length} running target binary process(es): ${locked.map((p) => `${p.name}(${p.pid})`).join(', ')}\n`;
    logStream.write(note);
    if (!buffered) process.stdout.write(note);
    return { ok: true, message: note };
  }

  const lines = [
    '[pre-flight] Running target binary holds a Windows file lock and will block cargo test:',
    ...locked.map((p) => `  - PID ${p.pid}: ${p.path}`),
    'Stop the process (e.g. `node scripts/local-ci.mjs core --stop-gateway` or `Stop-Process -Id <pid>`) and retry.',
  ];
  const text = `${lines.join('\n')}\n`;
  logStream.write(text);
  return { ok: false, message: text };
}

function hashFile(hash, filePath) {
  if (!fs.existsSync(filePath)) return hash.update('missing');
  return hash.update(fs.readFileSync(filePath));
}

function hashGitRepo(hash, repoDir, pathFilters = []) {
  hash.update(gitRun(repoDir, ['rev-parse', 'HEAD']));
  const filterArgs = pathFilters.length ? ['--', ...pathFilters] : [];
  hash.update(execFileSync('git', ['diff', 'HEAD', ...filterArgs], { cwd: repoDir, maxBuffer: 50 * 1024 * 1024 }));
  const untracked = execFileSync(
    'git',
    ['ls-files', '--others', '--exclude-standard', '-z', ...filterArgs],
    { cwd: repoDir, encoding: 'utf8' },
  );
  for (const rel of untracked.split('\0').filter(Boolean).sort()) {
    hash.update(rel);
    hashFile(hash, path.join(repoDir, rel));
  }
}

function createSuites(scannedWorkflows, { fast = false } = {}) {
  const consoleBaseSteps = [
    ['lockfile:check', 'pnpm install --frozen-lockfile --lockfile-only --offline'],
    ...(extractLocalStepsForSuite(scannedWorkflows, 'console') ?? [
      ['release:check', 'pnpm release:check'],
      ['check:architecture', 'pnpm check:architecture'],
      ['check:circular', 'pnpm check:circular'],
      ['lint', 'pnpm lint'],
      ['check:i18n', 'pnpm check:i18n'],
      ['check:dep', 'pnpm check:dep'],
      ['check:type', 'pnpm check:type'],
      ['test:unit', 'pnpm test:unit'],
    ]),
    ['build:workbench', 'pnpm build:workbench'],
  ];

  const consoleEnv = {
    CI: 'true',
    NO_COLOR: '1',
    TURBO_OUTPUT_LOGS: 'full',
    ...(fast ? { TURBO_AFFECTED: '1' } : {}),
  };

  return {
    core: {
      cwd: ROOT,
      preflight: 'targetLock',
      steps: extractLocalStepsForSuite(scannedWorkflows, 'core') ?? [
        ['cargo fmt', 'cargo fmt --all -- --check'],
        ['cargo clippy', 'cargo clippy --workspace --all-targets -- -D warnings'],
        ['cargo test', 'cargo test --workspace --lib --bins --tests'],
      ],
      fingerprint: (hash) => {
        hashGitRepo(hash, ROOT, ['crates', 'Cargo.toml', 'Cargo.lock']);
        hash.update(runCmdSync('rustc', ['--version']).stdout);
      },
    },
    console: {
      cwd: path.join(ROOT, 'console'),
      env: consoleEnv,
      steps: orderConsoleSteps(consoleBaseSteps, { fast }),
      fingerprint: (hash) => {
        hash.update(fast ? 'mode:fast' : 'mode:full');
        hashGitRepo(hash, path.join(ROOT, 'console'));
        const modYaml = path.join(ROOT, 'console', 'node_modules', '.modules.yaml');
        hash.update(fs.existsSync(modYaml) ? String(fs.statSync(modYaml).mtimeMs) : 'missing');
        hash.update(process.version);
      },
    },
    docker: {
      cwd: ROOT,
      steps: extractLocalStepsForSuite(scannedWorkflows, 'docker') ?? [
        ['docker compose', 'docker compose config -q'],
      ],
      fingerprint: (hash) => {
        hashFile(hash, path.join(ROOT, 'docker-compose.yml'));
        hashFile(hash, path.join(ROOT, '.env'));
      },
    },
    glossary: {
      cwd: ROOT,
      steps: [['check:glossary', 'node scripts/check-glossary.mjs']],
      fingerprint: (hash) => {
        hashFile(hash, path.join(ROOT, 'GLOSSARY.json'));
        hashFile(hash, path.join(ROOT, 'scripts', 'check-glossary.mjs'));
        hashGitRepo(hash, path.join(ROOT, 'console'), GLOSSARY_LOCALE_GLOBS);
        hashGitRepo(hash, ROOT, [...GLOSSARY_ROOT_DOCS, ...GLOSSARY_EXTRA_DOC_PATHS]);
      },
    },
    secrets: {
      cwd: ROOT,
      steps: [['check:secrets', 'node scripts/check-secrets.mjs']],
      fingerprint: (hash) => {
        hashFile(hash, path.join(ROOT, '.gitleaks.toml'));
        hashFile(hash, path.join(ROOT, '.gitleaksignore'));
        hashFile(hash, path.join(ROOT, 'scripts', 'check-secrets.mjs'));
        hashGitRepo(hash, ROOT);
      },
    },
    vscode: {
      cwd: path.join(ROOT, 'extensions', 'vscode'),
      steps: [
        ['vscode:sync', 'pnpm install --offline'],
        ['vscode:typecheck', 'pnpm typecheck'],
        ['vscode:build', 'pnpm build'],
        ['vscode:test', 'pnpm test'],
      ],
      fingerprint: (hash) => {
        hashGitRepo(hash, ROOT, ['extensions/vscode']);
        hashGitRepo(hash, path.join(ROOT, 'console'), ['packages/sdk']);
      },
    },
  };
}

function readGitMeta() {
  try {
    return `${gitRun(ROOT, ['rev-parse', '--abbrev-ref', 'HEAD'])} @ ${gitRun(ROOT, ['rev-parse', '--short', 'HEAD'])}`;
  } catch {
    return 'unknown';
  }
}

function suiteFingerprint(name, steps, suites) {
  const hash = crypto.createHash('sha256');
  hash.update(name).update(JSON.stringify(steps));
  hashFile(hash, fileURLToPath(import.meta.url));
  try {
    suites[name]?.fingerprint?.(hash);
    return hash.digest('hex');
  } catch {
    return null;
  }
}

function runStep(name, command, cwd, env, logStream, { buffered = false } = {}) {
  const startedAt = Date.now();
  const banner = `\n> [${name}] (${new Date(startedAt).toISOString()}) ${command}\n`;
  let captured = '';

  const emitChunk = (chunk, isErr = false) => {
    const text = chunk.toString();
    logStream.write(text);
    if (buffered) {
      captured += text;
    } else {
      (isErr ? process.stderr : process.stdout).write(text);
    }
  };

  if (buffered) {
    captured += banner;
    logStream.write(banner);
  } else if (isInteractiveTTY()) {
    stepLine('INFO', name, palette.dim(command));
    logStream.write(banner);
  } else {
    process.stdout.write(banner);
    logStream.write(banner);
  }

  return new Promise((resolve) => {
    const child = spawn(command, {
      cwd,
      env: { ...process.env, ...env },
      shell: true,
      stdio: ['ignore', 'pipe', 'pipe'],
      windowsHide: true,
    });
    child.stdout.on('data', (chunk) => emitChunk(chunk, false));
    child.stderr.on('data', (chunk) => emitChunk(chunk, true));
    child.on('error', (err) => {
      emitChunk(`${err.message}\n`, true);
      resolve({ captured, code: 1, name, seconds: (Date.now() - startedAt) / 1000 });
    });
    child.on('close', (code) => {
      resolve({ captured, code: code ?? 1, name, seconds: (Date.now() - startedAt) / 1000 });
    });
  });
}

function groupStepsForSuite(name, steps, concurrentGuards) {
  if (name !== 'console' || !concurrentGuards) {
    return steps.map((step) => [step]);
  }
  const batches = [];
  let guardBatch = [];
  for (const step of steps) {
    if (isParallelGuardStep(step)) {
      guardBatch.push(step);
    } else {
      if (guardBatch.length > 0) {
        batches.push(guardBatch);
        guardBatch = [];
      }
      batches.push([step]);
    }
  }
  if (guardBatch.length > 0) batches.push(guardBatch);
  return batches;
}

async function runSuite({
  name,
  steps,
  cwd,
  env,
  useCache,
  runStream,
  store,
  suites,
  buffered = false,
  concurrentGuards = false,
  stopGateway = false,
}) {
  const startedAt = Date.now();
  const logPath = path.join(store.logsDir, `ci-${name}.log`);
  const fp = suiteFingerprint(name, steps, suites);
  const cached = useCache && fp ? store.readCache()[name] : null;
  if (cached && cached.hash === fp) {
    const msg = `=== local-ci: ${name} [CACHE HIT] (unchanged since ${cached.at}, --no-cache to force) ===\n`;
    if (isInteractiveTTY()) {
      stepLine('CACHE', name, `cache hit (unchanged since ${cached.at.slice(0, 19)})`);
    } else {
      process.stdout.write(msg);
    }
    runStream?.write(msg);
    return { name, code: 0, seconds: 0, cached: true, logPath };
  }

  fs.mkdirSync(store.logsDir, { recursive: true });
  const logStream = fs.createWriteStream(logPath, { encoding: 'utf8' });
  const header = `=== local-ci: ${name} (${new Date().toISOString()}, ${readGitMeta()}) ===\n`;
  let stdoutBuf = header;
  logStream.write(header);
  if (!buffered && !isInteractiveTTY()) {
    process.stdout.write(header);
  }

  const results = [];
  let failedCode = 0;

  if (suites[name]?.preflight === 'targetLock' && steps.some(([, cmd]) => cmd.includes('cargo test'))) {
    const check = handleLockedTargetBinaries({ stopGateway, logStream, buffered });
    if (check.message) {
      stdoutBuf += check.message;
      if (!buffered && !isInteractiveTTY()) process.stdout.write(check.message);
    }
    if (!check.ok) {
      results.push({ code: 1, name: 'preflight:target-lock', seconds: 0 });
      failedCode = 1;
    }
  }

  if (failedCode === 0) {
    const batches = groupStepsForSuite(name, steps, concurrentGuards);
    for (const batch of batches) {
      if (batch.length === 1) {
        const [step, command] = batch[0];
        const res = await runStep(step, command, cwd, env, logStream, { buffered });
        stdoutBuf += res.captured;
        results.push({ code: res.code, name: res.name, seconds: res.seconds });
        if (res.code !== 0) {
          failedCode = res.code;
          break;
        }
      } else {
        const batchRes = await Promise.all(
          batch.map(([step, command]) =>
            runStep(step, command, cwd, env, logStream, { buffered: true }),
          ),
        );
        for (const res of batchRes) {
          stdoutBuf += res.captured;
          if (!buffered && !isInteractiveTTY()) {
            process.stdout.write(res.captured);
          } else if (!buffered && isInteractiveTTY()) {
            stepLine(res.code === 0 ? 'OK' : 'FAIL', res.name, `${res.seconds.toFixed(1)}s`);
          }
          results.push({ code: res.code, name: res.name, seconds: res.seconds });
          if (res.code !== 0 && failedCode === 0) failedCode = res.code;
        }
        if (failedCode !== 0) break;
      }
    }
  }

  const total = results.reduce((s, r) => s + r.seconds, 0);
  const wallSeconds = (Date.now() - startedAt) / 1000;
  const summary =
    `\n--- Summary: ${name} (${wallSeconds.toFixed(1)}s wall, ${total.toFixed(1)}s step-sum) ---\n` +
    results.map((r) => `[${r.code === 0 ? 'PASS' : `FAIL ${r.code}`}] ${r.name} (${r.seconds.toFixed(1)}s)`).join('\n') +
    '\n';
  stdoutBuf += summary;
  logStream.write(summary);
  runStream?.write(stdoutBuf);
  if (buffered && !isInteractiveTTY()) {
    process.stdout.write(stdoutBuf);
  } else if (!buffered && !isInteractiveTTY()) {
    process.stdout.write(summary);
  }
  await new Promise((r) => logStream.end(r));

  if (failedCode === 0) store.writeCache(name, fp);
  else store.clearCache(name);
  return { name, code: failedCode, seconds: wallSeconds, cached: false, logPath };
}

function showLogs(store, showHeader = true) {
  const files = store.listLogFiles();
  if (!files.length) return console.log(`No ci-*.log files found in ${store.logsDir}.`);

  if (isInteractiveTTY()) {
    if (showHeader) badgeHeader('CI LOGS', store.logsDir);
    const rows = files.map((file) => {
      const lines = fs.readFileSync(path.join(store.logsDir, file), 'utf8').split(/\r?\n/).filter(Boolean);
      const summaryLines = lines.filter((l) => l.startsWith('[PASS]') || l.startsWith('[FAIL'));
      const hasFail = summaryLines.some((l) => l.startsWith('[FAIL'));
      const status = summaryLines.length === 0 ? palette.dim('UNKNOWN') : hasFail ? palette.red('FAIL') : palette.green('PASS');
      const last = summaryLines.at(-1) ?? lines.at(-1) ?? '';
      return [palette.bold(file), status, palette.dim(last.slice(0, 68))];
    });
    console.log(renderTable(['Log File', 'Status', 'Latest Step'], rows));
    outroSummary({ ok: files.length });
    return;
  }

  for (const file of files) {
    const lines = fs.readFileSync(path.join(store.logsDir, file), 'utf8').split(/\r?\n/);
    const idx = lines.findIndex((l) => l.startsWith('--- Summary:'));
    console.log(`\n=== ${file} ===`);
    if (lines[0]) console.log(lines[0]);
    for (const line of (idx >= 0 ? lines.slice(idx) : lines.slice(-8)).filter(Boolean)) console.log(line);
  }
}

function buildExecutionPlan({
  target,
  workflowFlag,
  jobFlag,
  withInstall,
  fast,
  scannedWorkflows,
  suites,
}) {
  if (workflowFlag) {
    const wf = scannedWorkflows.find((w) => w.id === workflowFlag);
    if (!wf) throw new Error(`Unknown workflow: ${workflowFlag}`);
    const jobs = extractRunnableJobs(wf, jobFlag);
    const mappedFallbackJobs = wf.jobs
      .filter((j) => (!jobFlag || j.id === jobFlag) && j.localSuite && suites[j.localSuite])
      .filter((j) => !jobs.some((rj) => rj.id === j.id))
      .map((j) => ({
        cwdRel: j.workingDirectory ?? null,
        id: j.id,
        localSuite: j.localSuite,
        name: j.name,
        steps: suites[j.localSuite].steps,
      }));
    const allJobs = [...jobs, ...mappedFallbackJobs];
    if (allJobs.length === 0) throw new Error(`No locally runnable jobs in workflow: ${workflowFlag}`);
    return {
      meta: {
        jobId: jobFlag,
        target: allJobs.length === 1 && allJobs[0].localSuite ? allJobs[0].localSuite : wf.id,
        title: jobFlag ? `${wf.name} (${jobFlag})` : wf.name,
        workflowId: wf.id,
      },
      executionPlan: allJobs.map((job) => {
        const suiteKey = job.localSuite || job.id;
        const baseSuite = suites[suiteKey];
        return {
          cwd: baseSuite?.cwd ?? (job.cwdRel ? path.join(ROOT, job.cwdRel) : ROOT),
          env: baseSuite?.env ?? (job.cwdRel === 'console' ? suites.console.env : undefined),
          name: suiteKey,
          steps: baseSuite?.steps ?? job.steps,
        };
      }),
    };
  }

  const valid = [...Object.keys(suites), 'all'];
  if (!target || !valid.includes(target)) {
    return null;
  }
  // Schedule heaviest suites first so core/secrets/vscode finish while console runs in parallel.
  const queue =
    target === 'all' ? ['console', 'core', 'secrets', 'vscode', 'glossary', 'docker'] : [target];
  const matchedWf =
    target === 'all'
      ? null
      : scannedWorkflows.find((w) => w.id === target || w.jobs.some((j) => j.localSuite === target));
  const matchedJob = matchedWf?.jobs.find((j) => j.localSuite === target);
  return {
    meta: {
      jobId: matchedJob?.id ?? null,
      target,
      title: matchedJob
        ? `${matchedWf.name} · ${matchedJob.name}`
        : target === 'all'
          ? `All Verification Workflows${fast ? ' (fast)' : ''}`
          : target,
      workflowId: matchedWf?.id ?? null,
    },
    executionPlan: queue.map((name) => {
      const suite = suites[name];
      const steps =
        name === 'console' && withInstall
          ? orderConsoleSteps(
              [
                ['pnpm install', 'pnpm install --frozen-lockfile'],
                ...suite.steps.filter(([label]) => label !== 'lockfile:check'),
              ],
              { fast },
            )
          : suite.steps;
      return { cwd: suite.cwd, env: suite.env, name, steps };
    }),
  };
}

async function runPlanWithWorkers(jobs, workerCount, runner) {
  if (workerCount <= 1 || jobs.length <= 1) {
    const results = [];
    for (const job of jobs) {
      results.push(await runner(job, false));
    }
    return results;
  }

  const results = new Array(jobs.length);
  let cursor = 0;
  const worker = async () => {
    while (true) {
      const idx = cursor;
      cursor += 1;
      if (idx >= jobs.length) return;
      results[idx] = await runner(jobs[idx], true);
    }
  };
  await Promise.all(Array.from({ length: Math.min(workerCount, jobs.length) }, () => worker()));
  return results;
}

async function main() {
  const parsed = parseCliArgs(process.argv.slice(2), {
    booleanFlags: ['--install', '--no-cache', '--fast', '--changed', '--serial', '--stop-gateway'],
    valueFlags: ['--workflow', '--job', '--jobs'],
  });
  if (parsed.help) {
    console.log(HELP);
    return 0;
  }

  const workflowFlag = parsed.values['--workflow'] ?? null;
  const jobFlag = parsed.values['--job'] ?? null;
  let target = parsed.positionals[0];
  let headerShown = false;
  const store = createCiStore();

  if (!target && !workflowFlag && isInteractiveTTY() && process.stdin.isTTY) {
    await animateBanner('LOCAL CI', 'Interactive Suite Selector');
    headerShown = true;
    target = await promptSelect('Select CI suite:', [
      { value: 'all', label: 'all', hint: 'secrets + glossary + core + console + vscode + docker' },
      { value: 'core', label: 'core', hint: 'cargo fmt, clippy, test' },
      { value: 'console', label: 'console', hint: 'lint-first, typecheck, unit, build' },
      { value: 'glossary', label: 'glossary', hint: 'GLOSSARY.json check' },
      { value: 'secrets', label: 'secrets', hint: 'gitleaks secret scan' },
      { value: 'docker', label: 'docker', hint: 'docker compose config' },
      { value: 'vscode', label: 'vscode', hint: 'extension typecheck/build/test' },
      { value: 'logs', label: 'logs', hint: 'Summarize ~/.operon/logs/ci' },
      { value: 'scan', label: 'scan', hint: 'Inspect parsed GitHub workflows JSON' },
    ]);
  }

  if (target === 'logs') {
    showLogs(store, !headerShown);
    return 0;
  }
  const scannedWorkflows = scanGithubWorkflows(ROOT);
  if (target === 'scan') {
    console.log(JSON.stringify(scannedWorkflows, null, 2));
    return 0;
  }

  const withInstall = parsed.flags.has('--install');
  const useCache = !parsed.flags.has('--no-cache') && !withInstall;
  const fast = parsed.flags.has('--fast') || parsed.flags.has('--changed');
  const serial = parsed.flags.has('--serial');
  const stopGateway = parsed.flags.has('--stop-gateway');
  const jobsCount = resolveSuiteConcurrency({
    requestedJobs: parsed.values['--jobs'] ?? null,
    serial,
  });
  const concurrentGuards = !serial && os.availableParallelism() > 4 && os.totalmem() >= 8 * GB;

  const suites = createSuites(scannedWorkflows, { fast });
  const built = buildExecutionPlan({
    fast,
    jobFlag,
    scannedWorkflows,
    suites,
    target,
    withInstall,
    workflowFlag,
  });
  if (!built) {
    console.error(HELP);
    return 2;
  }

  const { meta, executionPlan } = built;
  if (isInteractiveTTY() && !headerShown) {
    badgeHeader(
      'LOCAL CI',
      `${meta.title}${useCache ? '' : ' (no-cache)'}${jobsCount > 1 ? ` · x${jobsCount}` : ''}`,
    );
  }

  const { entry, logPath } = await store.createHistoryEntry(meta, readGitMeta());
  const runStream = fs.createWriteStream(logPath, { encoding: 'utf8' });
  const wallStart = Date.now();

  const results = await runPlanWithWorkers(executionPlan, jobsCount, (job, buffered) =>
    runSuite({
      ...job,
      buffered,
      concurrentGuards,
      runStream,
      stopGateway,
      store,
      suites,
      useCache,
    }),
  );

  await new Promise((r) => runStream.end(r));
  const wallTotal = (Date.now() - wallStart) / 1000;
  const fail = results.find((r) => r.code !== 0);
  await store.finalizeHistoryEntry(entry.runId, fail ? 'fail' : 'pass', wallTotal, summarizeRunLogMetrics(logPath));

  if (isInteractiveTTY()) {
    console.log(
      renderTable(
        ['Suite', 'Result', 'Time', 'Log'],
        results.map((r) => {
          const status =
            r.code !== 0
              ? palette.red(`FAIL ${r.code}`)
              : r.cached
                ? palette.amber('CACHE')
                : palette.green('PASS');
          return [palette.bold(r.name), status, palette.dim(formatDuration(r.seconds * 1000)), palette.dim(r.logPath)];
        }),
      ),
    );
    outroSummary({
      ok: results.filter((r) => r.code === 0).length,
      fail: results.filter((r) => r.code !== 0).length,
      totalMs: wallTotal * 1000,
      noteLines: fail ? readFailureTail(fail.logPath) : [],
      noteTitle: fail ? `Failure tail (${fail.name})` : undefined,
    });
  } else if (executionPlan.length > 1) {
    console.log(`\n=== local-ci: ${meta.target} (${wallTotal.toFixed(1)}s wall) ===`);
    for (const r of results) {
      const status = r.code !== 0 ? `FAIL ${r.code}` : r.cached ? 'CACHE' : 'PASS';
      console.log(`[${status}] ${r.name} (${r.seconds.toFixed(1)}s) -> ${r.logPath}`);
    }
  }
  return fail ? fail.code : 0;
}

if (isMain(import.meta.url)) {
  main()
    .then((code) => process.exit(code))
    .catch((err) => {
      console.error(err.message);
      process.exit(2);
    });
}
