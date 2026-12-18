import assert from 'node:assert/strict';
import test from 'node:test';
import { resolveTurboConcurrency } from '../../console/scripts/turbo-exec.mjs';
import { orderConsoleSteps, resolveSuiteConcurrency } from '../local-ci.mjs';

const GB = 1024 ** 3;

test('resolveSuiteConcurrency scales up on workstation and drops to serial on VPS limits', () => {
  assert.equal(resolveSuiteConcurrency({ cores: 2, totalMemBytes: 4 * GB }), 1);
  assert.equal(resolveSuiteConcurrency({ cores: 16, totalMemBytes: 32 * GB, serial: true }), 1);
  assert.equal(resolveSuiteConcurrency({ cores: 16, totalMemBytes: 32 * GB }), 4);
  assert.equal(resolveSuiteConcurrency({ cores: 16, totalMemBytes: 32 * GB, requestedJobs: '2' }), 2);
});

test('resolveTurboConcurrency protects low-spec hosts and speeds up typecheck on dev hosts', () => {
  assert.equal(resolveTurboConcurrency('typecheck', { cores: 2, totalMemBytes: 4 * GB, envValue: '' }), '1');
  assert.equal(resolveTurboConcurrency('typecheck', { cores: 16, totalMemBytes: 32 * GB, envValue: '' }), '4');
  assert.equal(resolveTurboConcurrency('build', { cores: 16, totalMemBytes: 32 * GB, envValue: '' }), '2');
  assert.equal(resolveTurboConcurrency('typecheck', { cores: 16, totalMemBytes: 32 * GB, envValue: '3' }), '3');
});

test('orderConsoleSteps places fast guards and lint before heavy typecheck and drops workbench build in fast mode', () => {
  const input = [
    ['lockfile:check', 'pnpm install'],
    ['release:check', 'pnpm release:check'],
    ['check:type', 'pnpm check:type'],
    ['lint', 'pnpm lint'],
    ['check:i18n', 'pnpm check:i18n'],
    ['test:unit', 'pnpm test:unit'],
    ['build:workbench', 'pnpm build:workbench'],
  ];
  const fullNames = orderConsoleSteps(input).map(([name]) => name);
  assert.deepEqual(fullNames, [
    'lockfile:check',
    'release:check',
    'check:i18n',
    'lint',
    'check:type',
    'test:unit',
    'build:workbench',
  ]);

  const fastNames = orderConsoleSteps(input, { fast: true }).map(([name]) => name);
  assert.equal(fastNames.includes('build:workbench'), false);

  const workflowInput = [
    ['lockfile:check', 'pnpm install --frozen-lockfile --lockfile-only --offline'],
    ['Workspace types', 'pnpm check:type'],
    ['Lint', 'pnpm lint'],
    ['Translations', 'pnpm check:i18n'],
    ['Unit tests', 'pnpm test:unit'],
    ['Dependency declarations', 'pnpm check:dep'],
  ];
  assert.deepEqual(
    orderConsoleSteps(workflowInput).map(([name]) => name),
    ['lockfile:check', 'Translations', 'Lint', 'Workspace types', 'Unit tests', 'Dependency declarations'],
  );
});
