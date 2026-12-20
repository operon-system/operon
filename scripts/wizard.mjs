#!/usr/bin/env node
import { spawnSync } from 'node:child_process';
import fs from 'node:fs';
import path from 'node:path';
import { outro } from '@clack/prompts';
import {
  animateBanner,
  isMain,
  parseCliArgs,
  promptConfirm,
  promptSelect,
} from './lib/cli-ui.mjs';
import { ROOT, gitRun, resolveOperonHome } from './lib/exec.mjs';

const HELP = `Usage: node scripts/wizard.mjs [-h|--help]

Interactive Clack prompt wizard for daily Operon ops scripts:
  - Doctor              (scripts/doctor.mjs)
  - Local CI            (scripts/local-ci.mjs)
  - Switch opn binary   (scripts/switch.mjs)
  - Release tag ++      (scripts/releases.mjs --next)
  - Release status      (scripts/releases.mjs --commands)
  - Glossary & Secrets  (check-glossary.mjs / check-secrets.mjs)
  - Browser manifest    (crates/browser/scripts/sync-manifest.mjs)
  - Reset local DB      (scripts/db-reset.mjs)`;

function readWorkspaceMeta() {
  let gitMeta = '';
  try {
    gitMeta = `${gitRun(ROOT, ['rev-parse', '--abbrev-ref', 'HEAD'])} @ ${gitRun(ROOT, ['rev-parse', '--short', 'HEAD'])}`;
  } catch {}
  let mode = 'release';
  try {
    mode = fs.readFileSync(path.join(resolveOperonHome(), 'bin', '.mode'), 'utf8').trim() || 'release';
  } catch {}
  return [gitMeta, `opn:${mode}`].filter(Boolean).join(' · ');
}

function runNodeScript(scriptArgs) {
  const result = spawnSync(process.execPath, scriptArgs, {
    cwd: ROOT,
    stdio: 'inherit',
  });
  return result.status ?? 1;
}

async function runReleaseNextFlow() {
  const target = await promptSelect('Which release stream should be bumped?', [
    { value: 'console', label: 'console (console-v*)', hint: 'Web Console & Desktop · repo console', cmd: 'node scripts/releases.mjs --next console' },
    { value: 'cli', label: 'Operon CLI (cli-v*)', hint: 'opn CLI & Gateway · repo operon', cmd: 'node scripts/releases.mjs --next cli' },
    { value: 'all', label: 'all (cli-v* + console-v*)', hint: 'Both release streams', cmd: 'node scripts/releases.mjs --next all' },
  ]);

  const bump = await promptSelect('Select version bump:', [
    { value: 'patch', label: 'patch (x.y.Z+1)', hint: 'Default', cmd: `node scripts/releases.mjs --next ${target}` },
    { value: 'minor', label: 'minor (x.Y+1.0)', hint: 'Minor feature bump', cmd: `node scripts/releases.mjs --next ${target} --minor` },
    { value: 'major', label: 'major (X+1.0.0)', hint: 'Breaking bump', cmd: `node scripts/releases.mjs --next ${target} --major` },
  ]);

  const previewCode = runNodeScript(resolveWizardCommand('release-next', { target, bump, push: false }));
  if (previewCode !== 0) return previewCode;

  const shouldPush = await promptConfirm('Create and push the previewed tag(s) to origin now?', false);
  if (!shouldPush) {
    outro('Dry-run complete. No tags pushed.');
    return 0;
  }

  return runNodeScript(resolveWizardCommand('release-next', { target, bump, push: true }));
}

const WIZARD_TASKS = {
  doctor: {
    label: 'Doctor',
    hint: 'Parallel check: submodules, Rust, pnpm, Docker',
    cmd: 'node scripts/doctor.mjs',
    buildArgs: () => ['scripts/doctor.mjs'],
  },
  ci: {
    label: 'Local CI',
    hint: 'Run suites or view CI run logs',
    cmd: 'node scripts/local-ci.mjs',
    buildArgs: (opts = {}) => (opts.suite ? ['scripts/local-ci.mjs', opts.suite] : ['scripts/local-ci.mjs']),
  },
  switch: {
    label: 'Switch opn binary',
    hint: 'status, dev (--build), or release',
    cmd: 'node scripts/switch.mjs',
    buildArgs: (opts = {}) => {
      if (!opts.mode) return ['scripts/switch.mjs'];
      return opts.build && opts.mode === 'dev'
        ? ['scripts/switch.mjs', opts.mode, '--build']
        : ['scripts/switch.mjs', opts.mode];
    },
  },
  'release-next': {
    label: 'Release tag ++',
    hint: 'Preview & push cli-v* / console-v*',
    cmd: 'node scripts/releases.mjs --next <cli|console|all>',
    buildArgs: (opts = {}) => {
      const args = ['scripts/releases.mjs', '--next', opts.target || 'console'];
      if (opts.bump === 'minor') args.push('--minor');
      if (opts.bump === 'major') args.push('--major');
      if (opts.push) args.push('--push');
      return args;
    },
    runCustom: runReleaseNextFlow,
  },
  'release-status': {
    label: 'Release status',
    hint: 'Latest tags & install commands',
    cmd: 'node scripts/releases.mjs --commands',
    buildArgs: () => ['scripts/releases.mjs', '--commands'],
  },
  glossary: {
    label: 'Check glossary',
    hint: 'Simple English & GLOSSARY.json check',
    cmd: 'node scripts/check-glossary.mjs',
    buildArgs: () => ['scripts/check-glossary.mjs'],
  },
  secrets: {
    label: 'Check secrets',
    hint: 'Scan repo & dirty files with gitleaks',
    cmd: 'node scripts/check-secrets.mjs',
    buildArgs: () => ['scripts/check-secrets.mjs'],
  },
  'sync-manifest': {
    label: 'Sync browser manifest',
    hint: 'Fetch fingerprint-chromium releases',
    cmd: 'node crates/browser/scripts/sync-manifest.mjs --dry-run',
    buildArgs: (opts = {}) =>
      opts.dryRun
        ? ['crates/browser/scripts/sync-manifest.mjs', '--dry-run']
        : ['crates/browser/scripts/sync-manifest.mjs'],
    promptArgs: async () => ({
      dryRun: await promptConfirm('Preview upstream releases without writing manifest.json (--dry-run)?', true),
    }),
  },
  'db-reset': {
    label: 'Reset local DB',
    hint: 'Reset & seed local SQLite fixtures',
    cmd: 'node scripts/db-reset.mjs',
    buildArgs: (opts = {}) => (opts.all ? ['scripts/db-reset.mjs', '--all', '--yes'] : ['scripts/db-reset.mjs']),
  },
};

/**
 * Resolve script path and argv for a chosen wizard action without invoking child processes.
 */
export function resolveWizardCommand(action, options = {}) {
  const task = WIZARD_TASKS[action];
  if (!task) throw new Error(`Unknown wizard action: ${action}`);
  return task.buildArgs(options);
}

async function main() {
  const parsed = parseCliArgs(process.argv.slice(2), { allowPositionals: false });
  if (parsed.help) {
    console.log(HELP);
    return 0;
  }

  if (!process.stdin.isTTY || !process.stdout.isTTY) {
    console.error('Interactive wizard requires a TTY. Run a script directly, e.g. `node scripts/releases.mjs --commands`.');
    return 1;
  }

  const meta = readWorkspaceMeta();
  const menuOptions = Object.entries(WIZARD_TASKS).map(([value, task]) => ({
    value,
    label: task.label,
    hint: task.hint,
    cmd: task.cmd,
  }));

  let lastCode = 0;
  while (true) {
    await animateBanner('OPS WIZARD', meta);
    const action = await promptSelect('Choose a task:', menuOptions);
    const task = WIZARD_TASKS[action];
    if (task.runCustom) {
      lastCode = await task.runCustom();
    } else {
      const opts = task.promptArgs ? await task.promptArgs() : {};
      lastCode = runNodeScript(task.buildArgs(opts));
    }
    const again = await promptConfirm('Run another ops task?', true);
    if (!again) break;
  }

  outro('Ops wizard closed.');
  return lastCode;
}

if (isMain(import.meta.url)) {
  main()
    .then((code) => process.exit(code))
    .catch((err) => {
      console.error(err.message);
      process.exit(1);
    });
}
