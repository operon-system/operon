import assert from 'node:assert/strict';
import test from 'node:test';
import { resolveTurboConcurrency } from '../../console/scripts/turbo-exec.mjs';
import { orderConsoleSteps, resolveSuiteConcurrency } from '../local-ci.mjs';

test('resolveSuiteConcurrency runs full suite fan-out by default and honors serial or explicit jobs', () => {
  assert.equal(resolveSuiteConcurrency({ cores: 16 }), 6);
  assert.equal(resolveSuiteConcurrency({ cores: 16, serial: true }), 1);
  assert.equal(resolveSuiteConcurrency({ cores: 16, requestedJobs: '2' }), 2);
});

test('resolveTurboConcurrency uses host cores by default and honors TURBO_CONCURRENCY override', () => {
  assert.equal(resolveTurboConcurrency('typecheck', { cores: 16, envValue: '' }), '16');
  assert.equal(resolveTurboConcurrency('build', { cores: 16, envValue: '' }), '8');
  assert.equal(resolveTurboConcurrency('typecheck', { cores: 16, envValue: '1' }), '1');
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
