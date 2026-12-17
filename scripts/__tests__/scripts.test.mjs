import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import path from 'node:path';
import test from 'node:test';
import { fileURLToPath } from 'node:url';
import { mergeUpstreamReleases } from '../../crates/browser/scripts/sync-manifest.mjs';
import { resolveSwitchPaths } from '../switch.mjs';

const ROOT = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..', '..');

test('resolveSwitchPaths binds bin & mode files under resolved home dir', () => {
  const paths = resolveSwitchPaths('/tmp/operon-sandbox');
  assert.equal(paths.binDir, path.join('/tmp/operon-sandbox', 'bin'));
  assert.equal(paths.modeFile, path.join('/tmp/operon-sandbox', 'bin', '.mode'));
});

test('mergeUpstreamReleases preserves curated status & sha256 while adding new releases', () => {
  const current = {
    channels: { latest: '130.0' },
    releases: [
      {
        version: '130.0',
        status: 'recommended',
        notes: 'keep me',
        platforms: { win64: { asset_name: 'a.zip', sha256: 'abc123' } },
      },
    ],
  };
  const upstream = [
    {
      tag_name: 'v131.0',
      published_at: '2026-12-17T00:00:00Z',
      assets: [{ name: 'fc_windows_x64.zip', browser_download_url: 'https://example.com/fc.zip', size: 100 }],
    },
    {
      tag_name: 'v130.0',
      published_at: '2026-12-01T00:00:00Z',
      assets: [{ name: 'old_windows_x64.zip', browser_download_url: 'https://example.com/old.zip', size: 90 }],
    },
  ];
  const { nextManifest, discovered, channelChanged } = mergeUpstreamReleases(current, upstream);
  assert.deepEqual(discovered, ['131.0']);
  assert.equal(channelChanged, true);
  assert.equal(nextManifest.channels.latest, '131.0');
  const existing = nextManifest.releases.find((r) => r.version === '130.0');
  assert.equal(existing.status, 'recommended');
  assert.equal(existing.notes, 'keep me');
  assert.equal(existing.platforms.win64.sha256, 'abc123');
});

for (const script of [
  'scripts/check-glossary.mjs',
  'scripts/check-secrets.mjs',
  'scripts/db-reset.mjs',
  'scripts/local-ci.mjs',
  'scripts/releases.mjs',
  'scripts/switch.mjs',
  'crates/browser/scripts/sync-manifest.mjs',
]) {
  test(`${script} --help exits 0 and unknown flags fail fast`, () => {
    const helpRes = spawnSync(process.execPath, [path.join(ROOT, script), '--help'], {
      cwd: ROOT,
      encoding: 'utf8',
    });
    assert.equal(helpRes.status, 0);
    assert.match(helpRes.stdout, /Usage:/);

    const badRes = spawnSync(process.execPath, [path.join(ROOT, script), '--definitely-invalid-flag'], {
      cwd: ROOT,
      encoding: 'utf8',
    });
    assert.notEqual(badRes.status, 0);
    assert.match(badRes.stderr, /Unknown option/);
  });
}

test('non-TTY local-ci with no args fails fast with usage and switch defaults to status', () => {
  const ciRes = spawnSync(process.execPath, [path.join(ROOT, 'scripts/local-ci.mjs')], {
    cwd: ROOT,
    encoding: 'utf8',
  });
  assert.equal(ciRes.status, 2);
  assert.match(ciRes.stderr, /Usage:/);

  const swRes = spawnSync(process.execPath, [path.join(ROOT, 'scripts/switch.mjs')], {
    cwd: ROOT,
    encoding: 'utf8',
  });
  assert.equal(swRes.status, 0);
  assert.match(swRes.stdout, /mode:/);
});
