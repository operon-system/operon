#!/usr/bin/env node
import { spawnSync } from 'node:child_process';
import { cancel, confirm, isCancel, outro, select } from '@clack/prompts';
import { badgeHeader, isMain, parseCliArgs } from './lib/cli-ui.mjs';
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

function unwrap(value) {
  if (isCancel(value)) {
    cancel('Operation cancelled.');
    process.exit(0);
  }
  return value;
}

function runNodeScript(scriptArgs) {
  const result = spawnSync(process.execPath, scriptArgs, {
    cwd: ROOT,
    stdio: 'inherit',
  });
  return result.status ?? 1;
}

async function runReleaseNextFlow() {
  const target = unwrap(
    await select({
      message: 'Which release stream should be bumped?',
      options: [
        { value: 'console', label: 'console (console-v*)', hint: 'Web Console & Desktop' },
        { value: 'core', label: 'core (core-v*)', hint: 'opn CLI & Gateway' },
        { value: 'all', label: 'all (core-v* + console-v*)' },
      ],
    }),
  );

  const bump = unwrap(
    await select({
      message: 'Select version bump:',
      options: [
        { value: 'patch', label: 'patch (x.y.Z+1)', hint: 'Default' },
        { value: 'minor', label: 'minor (x.Y+1.0)' },
        { value: 'major', label: 'major (X+1.0.0)' },
      ],
    }),
  );

  const previewCode = runNodeScript(resolveWizardCommand('release-next', { target, bump, push: false }));
  if (previewCode !== 0) return previewCode;

  const shouldPush = unwrap(
    await confirm({
      message: 'Create and push the previewed tag(s) to origin now?',
      initialValue: false,
    }),
  );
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
    buildArgs: (opts = {}) => ['scripts/local-ci.mjs', opts.suite || 'all'],
    promptArgs: async () => {
      const suite = unwrap(
        await select({
          message: 'Select CI suite:',
          options: [
            { value: 'all', label: 'all', hint: 'secrets + glossary + core + console + vscode + docker' },
            { value: 'core', label: 'core', hint: 'cargo fmt, clippy, test' },
            { value: 'console', label: 'console', hint: 'type, lint, unit, build' },
            { value: 'glossary', label: 'glossary', hint: 'GLOSSARY.json check' },
            { value: 'secrets', label: 'secrets', hint: 'gitleaks secret scan' },
            { value: 'docker', label: 'docker', hint: 'docker compose config' },
            { value: 'vscode', label: 'vscode', hint: 'extension typecheck/build/test' },
            { value: 'logs', label: 'logs', hint: 'Summarize ~/.operon/logs/ci' },
          ],
        }),
      );
      return { suite };
    },
  },
  switch: {
    label: 'Switch opn binary',
    hint: 'status, dev (--build), or release',
    buildArgs: (opts = {}) => {
      const mode = opts.mode || 'status';
      return opts.build && mode === 'dev' ? ['scripts/switch.mjs', mode, '--build'] : ['scripts/switch.mjs', mode];
    },
    promptArgs: async () => {
      const choice = unwrap(
        await select({
          message: 'Switch opn binary mode:',
          options: [
            { value: 'status', label: 'status', hint: 'Show active ~/.operon/bin/opn mode' },
            { value: 'dev-build', label: 'dev --build', hint: 'Build debug CLI and switch' },
            { value: 'dev', label: 'dev', hint: 'Switch to existing debug CLI' },
            { value: 'release', label: 'release', hint: 'Switch to release binary' },
          ],
        }),
      );
      return choice === 'dev-build' ? { mode: 'dev', build: true } : { mode: choice };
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
    promptArgs: async () => {
      const dryRun = unwrap(
        await confirm({
          message: 'Preview upstream releases without writing manifest.json (--dry-run)?',
          initialValue: true,
        }),
      );
      return { dryRun };
    },
  },
  'db-reset': {
    label: 'Reset local DB',
    hint: 'Reset & seed local SQLite fixtures',
    buildArgs: (opts = {}) => (opts.all ? ['scripts/db-reset.mjs', '--all', '--yes'] : ['scripts/db-reset.mjs']),
    promptArgs: async () => {
      const scope = unwrap(
        await select({
          message: 'Select SQLite reset scope:',
          options: [
            { value: 'active', label: 'Active workspace only' },
            { value: 'all', label: 'All workspaces (--all)' },
          ],
        }),
      );
      const ok = unwrap(
        await confirm({
          message: 'Reset local SQLite tables and seed fixtures?',
          initialValue: false,
        }),
      );
      if (!ok) {
        outro('DB reset skipped.');
        return null;
      }
      return { all: scope === 'all' };
    },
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

  const action = unwrap(
    await select({
      message: 'Choose a task:',
      options: Object.entries(WIZARD_TASKS).map(([value, task]) => ({
        value,
        label: task.label,
        hint: task.hint,
      })),
    }),
  );

  const task = WIZARD_TASKS[action];
  if (task.runCustom) return await task.runCustom();

  const opts = task.promptArgs ? await task.promptArgs() : {};
  if (opts === null) return 0;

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
