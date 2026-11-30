import { spawn } from 'node:child_process';
import fs from 'node:fs';
import net from 'node:net';
import os from 'node:os';
import path from 'node:path';

import { expect, test } from '../console/node_modules/@playwright/test';

function isPortOpen(port: number, host = '127.0.0.1'): Promise<boolean> {
  return new Promise((resolve) => {
    const socket = net.createConnection({ host, port });
    socket.setTimeout(500);
    socket.on('connect', () => {
      socket.destroy();
      resolve(true);
    });
    socket.on('error', () => resolve(false));
    socket.on('timeout', () => {
      socket.destroy();
      resolve(false);
    });
  });
}

async function waitForHealth(timeoutMs = 30_000) {
  const deadline = Date.now() + timeoutMs;
  while (Date.now() < deadline) {
    try {
      const res = await fetch('http://127.0.0.1:8765/api/v1/health');
      if (res.ok) return;
    } catch {
      // daemon still starting
    }
    await new Promise((r) => setTimeout(r, 300));
  }
  throw new Error('Timed out waiting for operon daemon on 127.0.0.1:8765');
}

test.describe('Full-stack smoke (live Rust daemon + SQLite)', () => {
  test('seeds isolated SQLite via daemon and renders seeded profiles and tasks', async ({
    page,
  }) => {
    const repoRoot = path.resolve(import.meta.dirname, '..');
    const reuseDaemon = process.env.OPERON_E2E_REUSE_DAEMON === '1';
    const alreadyRunning = await isPortOpen(8765);

    if (alreadyRunning && !reuseDaemon) {
      throw new Error(
        'Port 8765 is already bound by an active daemon. Stop it to prevent mutating live SQLite, or pass OPERON_E2E_REUSE_DAEMON=1 explicitly.',
      );
    }

    let tmpDataDir: null | string = null;
    let daemonProc: null | ReturnType<typeof spawn> = null;

    try {
      if (!alreadyRunning) {
        tmpDataDir = fs.mkdtempSync(path.join(os.tmpdir(), 'operon-e2e-'));
        daemonProc = spawn(
          'cargo',
          [
            'run',
            '-p',
            'operon',
            '--bin',
            'operon',
            '--',
            'daemon',
            'start',
            '-H',
            '127.0.0.1',
            '-p',
            '8765',
            '-D',
            tmpDataDir,
          ],
          { cwd: repoRoot, stdio: 'ignore' },
        );
        await waitForHealth();
      }

      const resetRes = await fetch(
        'http://127.0.0.1:8765/api/v1/system/db/reset',
        {
          body: JSON.stringify({
            clearAll: true,
            workspaceId: 'local-default',
          }),
          headers: { 'Content-Type': 'application/json' },
          method: 'POST',
        },
      );
      expect(resetRes.ok).toBe(true);

      await page.goto('/browsers/index');
      await expect(page.getByText('TikTok Stealth Alpha')).toBeVisible();

      await page.goto('/tasks/index');
      await expect(page.locator('tbody tr').first()).toBeVisible();
    } finally {
      if (daemonProc) {
        daemonProc.kill();
      }
      if (tmpDataDir) {
        fs.rmSync(tmpDataDir, { force: true, recursive: true });
      }
    }
  });
});
