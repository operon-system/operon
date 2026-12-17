import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import path from 'node:path';
import test from 'node:test';
import { fileURLToPath } from 'node:url';
import { renderPlainReport } from '../doctor.mjs';

const ROOT = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..', '..');
const DOCTOR_PATH = path.join(ROOT, 'scripts', 'doctor.mjs');

test('renderPlainReport formats aligned status lines with optional fix hints', () => {
  const lines = renderPlainReport([
    { name: 'submodules', status: 'OK', detail: '1 ready', fix: '' },
    { name: '.env', status: 'WARN', detail: 'missing', fix: 'cp .env.example .env' },
  ]);
  assert.deepEqual(lines, [
    '[OK]   submodules    1 ready',
    '[WARN] .env          missing -> cp .env.example .env',
  ]);
});

test('doctor --help prints usage and exits 0', () => {
  const res = spawnSync(process.execPath, [DOCTOR_PATH, '--help'], { cwd: ROOT, encoding: 'utf8' });
  assert.equal(res.status, 0);
  assert.match(res.stdout, /Usage: node scripts\/doctor\.mjs/);
});

test('doctor --json outputs valid structured checks array', () => {
  const res = spawnSync(process.execPath, [DOCTOR_PATH, '--json'], { cwd: ROOT, encoding: 'utf8' });
  assert.ok(res.status === 0 || res.status === 1);
  const parsed = JSON.parse(res.stdout);
  assert.ok(Array.isArray(parsed.checks));
  assert.equal(parsed.checks.length, 10);
  for (const item of parsed.checks) {
    assert.ok(['OK', 'WARN', 'FAIL'].includes(item.status));
    assert.equal(typeof item.name, 'string');
    assert.equal(typeof item.detail, 'string');
  }
});
