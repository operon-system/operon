#!/usr/bin/env node
import { spawnSync } from 'node:child_process';
import { outro } from '@clack/prompts';
import { badgeHeader, isMain, parseCliArgs, promptConfirm, promptSelect } from './lib/cli-ui.mjs';
import { ROOT } from './lib/exec.mjs';

const HELP = `Usage: node scripts/wizard.mjs [-h|--help]

Interactive Clack prompt wizard for daily Operon ops scripts:
  - Release tag ++      (scripts/releases.mjs --next)
  - Release status      (scripts/releases.mjs --commands)
  - Local CI            (scripts/local-ci.mjs)
  - Switch opn binary   (scripts/switch.mjs)
  - Environment doctor  (scripts/doctor.mjs)
  - Glossary & Secrets  (check-glossary.mjs / check-secrets.mjs)
  - Browser manifest    (crates/browser/scripts/sync-manifest.mjs)
  - Reset local DB      (scripts/db-reset.mjs)`;

function runNodeScript(scriptArgs) {
  const result = spawnSync(process.execPath, scriptArgs, {
    cwd: ROOT,
    stdio: 'inherit',
  });
  return result.status ?? 1;
}

async function runReleaseNextFlow() {
  const target = await promptSelect('Which release stream should be bumped?', [
    { value: 'console', label: 'console (console-v*)', hint: 'Web Console & Desktop' },
    { value: 'core', label: 'core (core-v*)', hint: 'opn CLI & Gateway' },
    { value: 'all', label: 'all (core-v* + console-v*)' },
  ]);

  const bump = await promptSelect('Select version bump:', [
    { value: 'patch', label: 'patch (x.y.Z+1)', hint: 'Default' },
    { value: 'minor', label: 'minor (x.Y+1.0)' },
    { value: 'major', label: 'major (X+1.0.0)' },
  ]);

  const previewCode = runNodeScript(resolveWizardCommand('release-next', { target, bump, push: false }));
  if (previewCode !== 0) return previewCode;

  const shouldPush = await promptConfirm('Create and push the previewed tag(s) to origin now?', false);
  if (!shouldPush) {
    outro('Dry-run complete. No tags pushed.');
    return 0;
  }

  const pushCode = runNodeScript(resolveWizardCommand('release-next', { target, bump, push: true }));
  outro(pushCode === 0 ? 'Release tag(s) pushed.' : 'Release push failed.');
  return pushCode;
}

const WIZARD_TASKS = {
  doctor: {
    label: 'Doctor',
    hint: 'Parallel check: submodules, Rust, pnpm, Docker',
    buildArgs: () => ['scripts/doctor.mjs'],
  },
  ci: {
    label: 'Local CI',
    hint: 'Run suites or view CI run logs',
    buildArgs: (opts = {}) => (opts.suite ? ['scripts/local-ci.mjs', opts.suite] : ['scripts/local-ci.mjs']),
  },
  switch: {
    label: 'Switch opn binary',
    hint: 'status, dev (--build), or release',
    buildArgs: (opts = {}) => {
      if (!opts.mode) return ['scripts/switch.mjs'];
      return opts.build && opts.mode === 'dev'
        ? ['scripts/switch.mjs', opts.mode, '--build']
        : ['scripts/switch.mjs', opts.mode];
    },
  },
  'release-next': {
    label: 'Release tag ++',
    hint: 'Preview & push core-v* / console-v*',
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
    buildArgs: () => ['scripts/releases.mjs', '--commands'],
  },
  glossary: {
    label: 'Check glossary',
    hint: 'Simple English & GLOSSARY.json check',
    buildArgs: () => ['scripts/check-glossary.mjs'],
  },
  secrets: {
    label: 'Check secrets',
    hint: 'Scan repo & dirty files with gitleaks',
    buildArgs: () => ['scripts/check-secrets.mjs'],
  },
  'sync-manifest': {
    label: 'Sync browser manifest',
    hint: 'Fetch fingerprint-chromium releases',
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
    console.error('Interactive wizard requires a TTY. Run a script directly, e.g. `pnpm release -- --commands`.');
    return 1;
  }

  badgeHeader('OPS WIZARD', 'Daily Development & Release Tools');

  const action = await promptSelect(
    'Choose a task:',
    Object.entries(WIZARD_TASKS).map(([value, task]) => ({
      value,
      label: task.label,
      hint: task.hint,
    })),
  );

  const task = WIZARD_TASKS[action];
  if (task.runCustom) return await task.runCustom();

  const opts = task.promptArgs ? await task.promptArgs() : {};
  const code = runNodeScript(task.buildArgs(opts));
  outro(code === 0 ? 'Done.' : `Exited with code ${code}.`);
  return code;
}

if (isMain(import.meta.url)) {
  main()
    .then((code) => process.exit(code))
    .catch((err) => {
      console.error(err.message);
      process.exit(1);
    });
}
