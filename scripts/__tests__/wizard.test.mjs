import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import path from 'node:path';
import test from 'node:test';
import { fileURLToPath } from 'node:url';
import { resolveWizardCommand } from '../wizard.mjs';

const ROOT = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..', '..');
const WIZARD_PATH = path.join(ROOT, 'scripts', 'wizard.mjs');

test('resolveWizardCommand builds expected arguments for daily ops scripts', () => {
  assert.deepEqual(
    resolveWizardCommand('release-next', { target: 'console', bump: 'minor', push: true }),
    ['scripts/releases.mjs', '--next', 'console', '--minor', '--push'],
  );
  assert.deepEqual(
    resolveWizardCommand('release-next', { target: 'core', bump: 'patch', push: false }),
    ['scripts/releases.mjs', '--next', 'core'],
  );
  assert.deepEqual(resolveWizardCommand('release-status'), ['scripts/releases.mjs', '--commands']);
  assert.deepEqual(resolveWizardCommand('ci', { suite: 'core' }), ['scripts/local-ci.mjs', 'core']);
  assert.deepEqual(resolveWizardCommand('switch', { mode: 'dev', build: true }), ['scripts/switch.mjs', 'dev', '--build']);
  assert.deepEqual(resolveWizardCommand('doctor'), ['scripts/doctor.mjs']);
  assert.deepEqual(resolveWizardCommand('glossary'), ['scripts/check-glossary.mjs']);
  assert.deepEqual(resolveWizardCommand('secrets'), ['scripts/check-secrets.mjs']);
  assert.deepEqual(resolveWizardCommand('sync-manifest', { dryRun: true }), [
    'crates/browser/scripts/sync-manifest.mjs',
    '--dry-run',
  ]);
  assert.deepEqual(resolveWizardCommand('db-reset', { all: true }), ['scripts/db-reset.mjs', '--all', '--yes']);
  assert.throws(() => resolveWizardCommand('unknown'), /Unknown wizard action/);
});

test('wizard --help exits cleanly without waiting on stdin', () => {
  const res = spawnSync(process.execPath, [WIZARD_PATH, '--help'], { cwd: ROOT, encoding: 'utf8' });
  assert.equal(res.status, 0);
  assert.match(res.stdout, /Interactive Clack prompt wizard/i);
});

test('wizard exits cleanly with error in non-TTY environment', () => {
  const res = spawnSync(process.execPath, [WIZARD_PATH], { cwd: ROOT, encoding: 'utf8', stdio: 'pipe' });
  assert.equal(res.status, 1);
  assert.match(res.stderr, /requires a TTY/i);
});
