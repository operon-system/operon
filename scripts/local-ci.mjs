#!/usr/bin/env node
import crypto from 'node:crypto';
import { execFileSync, spawn } from 'node:child_process';
import fs from 'node:fs';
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

const HELP = `Usage: node scripts/local-ci.mjs <secrets|glossary|core|console|vscode|docker|all|logs|scan> [--workflow <id> [--job <id>]] [--install] [--no-cache] [-h|--help]`;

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

function createSuites(scannedWorkflows) {
  return {
    core: {
      cwd: ROOT,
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
      env: { CI: 'true', NO_COLOR: '1', TURBO_OUTPUT_LOGS: 'full' },
      steps: [
        ['lockfile:check', 'pnpm install --frozen-lockfile --lockfile-only --offline'],
        ...(extractLocalStepsForSuite(scannedWorkflows, 'console') ?? [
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
      fingerprint: (hash) => {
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

function teeWrite(text, logStream, runStream, toStderr = false) {
  (toStderr ? process.stderr : process.stdout).write(text);
  logStream.write(text);
  runStream?.write(text);
}

function runStep(name, command, cwd, env, logStream, runStream) {
  const startedAt = Date.now();
  const banner = `\n> [${name}] (${new Date(startedAt).toISOString()}) ${command}\n`;
  if (isInteractiveTTY()) {
    stepLine('INFO', name, palette.dim(command));
    logStream.write(banner);
    runStream?.write(banner);
  } else {
    teeWrite(banner, logStream, runStream);
  }
  return new Promise((resolve) => {
    const child = spawn(command, {
      cwd,
      env: { ...process.env, ...env },
      shell: true,
      stdio: ['ignore', 'pipe', 'pipe'],
      windowsHide: true,
    });
    child.stdout.on('data', (chunk) => teeWrite(chunk, logStream, runStream));
    child.stderr.on('data', (chunk) => teeWrite(chunk, logStream, runStream, true));
    child.on('error', (err) => {
      teeWrite(`${err.message}\n`, logStream, runStream, true);
      resolve({ name, code: 1, seconds: (Date.now() - startedAt) / 1000 });
    });
    child.on('close', (code) => resolve({ name, code: code ?? 1, seconds: (Date.now() - startedAt) / 1000 }));
  });
}

async function runSuite({ name, steps, cwd, env, useCache, runStream, store, suites }) {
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
  if (!isInteractiveTTY()) process.stdout.write(header);
  logStream.write(header);
  runStream?.write(header);

  const results = [];
  let failedCode = 0;
  for (const [step, command] of steps) {
    const res = await runStep(step, command, cwd, env, logStream, runStream);
    results.push(res);
    if (res.code !== 0) {
      failedCode = res.code;
      break;
    }
  }

  const total = results.reduce((s, r) => s + r.seconds, 0);
  const summary =
    `\n--- Summary: ${name} (${total.toFixed(1)}s) ---\n` +
    results.map((r) => `[${r.code === 0 ? 'PASS' : `FAIL ${r.code}`}] ${r.name} (${r.seconds.toFixed(1)}s)`).join('\n') +
    '\n';
  if (!isInteractiveTTY()) process.stdout.write(summary);
  logStream.write(summary);
  runStream?.write(summary);
  await new Promise((r) => logStream.end(r));

  if (failedCode === 0) store.writeCache(name, fp);
  else store.clearCache(name);
  return { name, code: failedCode, seconds: total, cached: false, logPath };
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

function buildExecutionPlan({ target, workflowFlag, jobFlag, withInstall, scannedWorkflows, suites }) {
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
  const queue = target === 'all' ? ['secrets', 'glossary', 'core', 'console', 'vscode', 'docker'] : [target];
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
          ? 'All Verification Workflows'
          : target,
      workflowId: matchedWf?.id ?? null,
    },
    executionPlan: queue.map((name) => {
      const suite = suites[name];
      const steps =
        name === 'console' && withInstall
          ? [['pnpm install', 'pnpm install --frozen-lockfile'], ...suite.steps.filter(([label]) => label !== 'lockfile:check')]
          : suite.steps;
      return { cwd: suite.cwd, env: suite.env, name, steps };
    }),
  };
}

async function main() {
  const parsed = parseCliArgs(process.argv.slice(2), {
    booleanFlags: ['--install', '--no-cache'],
    valueFlags: ['--workflow', '--job'],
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
      { value: 'console', label: 'console', hint: 'type, lint, unit, build' },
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
  const suites = createSuites(scannedWorkflows);
  const built = buildExecutionPlan({ target, workflowFlag, jobFlag, withInstall, scannedWorkflows, suites });
  if (!built) {
    console.error(HELP);
    return 2;
  }

  const { meta, executionPlan } = built;
  if (isInteractiveTTY() && !headerShown) {
    badgeHeader('LOCAL CI', `${meta.title}${useCache ? '' : ' (no-cache)'}`);
  }

  const { entry, logPath } = await store.createHistoryEntry(meta, readGitMeta());
  const runStream = fs.createWriteStream(logPath, { encoding: 'utf8' });

  const results = [];
  for (const job of executionPlan) {
    results.push(await runSuite({ ...job, useCache, runStream, store, suites }));
  }

  await new Promise((r) => runStream.end(r));
  const totalAll = results.reduce((s, r) => s + r.seconds, 0);
  const fail = results.find((r) => r.code !== 0);
  await store.finalizeHistoryEntry(entry.runId, fail ? 'fail' : 'pass', totalAll, summarizeRunLogMetrics(logPath));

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
      totalMs: totalAll * 1000,
      noteLines: fail ? readFailureTail(fail.logPath) : [],
      noteTitle: fail ? `Failure tail (${fail.name})` : undefined,
    });
  } else if (executionPlan.length > 1) {
    console.log(`\n=== local-ci: ${meta.target} (${totalAll.toFixed(1)}s) ===`);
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
