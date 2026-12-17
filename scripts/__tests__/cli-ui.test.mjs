import assert from 'node:assert/strict';
import test from 'node:test';
import {
  formatDuration,
  interpolateRgb,
  parseCliArgs,
  renderSelectFrame,
  renderShimmerText,
  renderTable,
  stripAnsi,
  truncateText,
} from '../lib/cli-ui.mjs';

test('stripAnsi removes ANSI color sequences', () => {
  assert.equal(stripAnsi('\x1b[38;2;56;189;248mhello\x1b[0m'), 'hello');
});

test('truncateText truncates cleanly with ellipsis when needed', () => {
  assert.equal(truncateText('hello world', 5), 'hell…');
  assert.equal(truncateText('ok', 10), 'ok');
});

test('formatDuration switches between ms and seconds cleanly', () => {
  assert.equal(formatDuration(42.4), '42ms');
  assert.equal(formatDuration(1534), '1.53s');
});

test('renderTable aligns visible column widths accurately', () => {
  const table = stripAnsi(
    renderTable(
      ['Tag', 'Date'],
      [
        ['core-v0.1.0', '2026-12-17'],
        ['v1', '2026-12-01'],
      ],
    ),
  );
  const lines = table.split('\n');
  assert.equal(lines.length, 4);
  assert.match(lines[0], /Tag\s+Date/);
  assert.match(lines[2], /core-v0\.1\.0\s+2026-12-17/);
  assert.match(lines[3], /v1\s+2026-12-01/);
});

test('parseCliArgs parses valid flags and throws on unknown flags or missing values', () => {
  const parsed = parseCliArgs(['--next', 'console', '--minor', 'extra'], {
    booleanFlags: ['--minor', '--push'],
    valueFlags: ['--next'],
  });
  assert.equal(parsed.values['--next'], 'console');
  assert.ok(parsed.flags.has('--minor'));
  assert.deepEqual(parsed.positionals, ['extra']);

  assert.throws(
    () => parseCliArgs(['--bogus'], { booleanFlags: ['--minor'] }),
    /Unknown option '--bogus'/,
  );
  assert.throws(
    () => parseCliArgs(['--next'], { valueFlags: ['--next'] }),
    /Missing value for option '--next'/,
  );
});

test('interpolateRgb and renderSelectFrame build bounded animated selector frames', () => {
  assert.deepEqual(
    interpolateRgb(
      [
        [0, 100, 200],
        [100, 200, 100],
      ],
      0.5,
    ),
    [50, 150, 150],
  );
  assert.equal(stripAnsi(renderShimmerText('OPERON', 1.2)), 'OPERON');

  const lines = renderSelectFrame({
    message: 'Choose a task:',
    options: [
      { value: 'doctor', label: 'Doctor', hint: 'Check environment', cmd: 'pnpm check:env' },
      { value: 'ci', label: 'Local CI', hint: 'Run suites', cmd: 'pnpm local-ci' },
    ],
    cursor: 0,
    frameIdx: 2,
    maxCols: 90,
  });
  const plain = lines.map((l) => stripAnsi(l));
  assert.ok(plain.some((l) => l.includes('Doctor') && l.includes('1')));
  assert.ok(plain.some((l) => l.includes('pnpm check:env')));
  assert.ok(plain.at(-1).includes('Enter select'));
});
