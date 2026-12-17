import assert from 'node:assert/strict';
import os from 'node:os';
import path from 'node:path';
import test from 'node:test';
import { ROOT, resolveOperonHome } from '../lib/exec.mjs';

test('ROOT points to operon repository root', () => {
  assert.equal(path.basename(ROOT), 'operon');
});

test('resolveOperonHome honors OPERON_HOME -> DATA_DIR -> ~/.operon precedence', () => {
  const origHome = process.env.OPERON_HOME;
  const origData = process.env.DATA_DIR;
  try {
    delete process.env.OPERON_HOME;
    delete process.env.DATA_DIR;
    assert.equal(resolveOperonHome(), path.join(os.homedir(), '.operon'));

    process.env.DATA_DIR = '/tmp/operon-data';
    assert.equal(resolveOperonHome(), '/tmp/operon-data');

    process.env.OPERON_HOME = '/tmp/operon-home';
    assert.equal(resolveOperonHome(), '/tmp/operon-home');
  } finally {
    if (origHome === undefined) delete process.env.OPERON_HOME;
    else process.env.OPERON_HOME = origHome;
    if (origData === undefined) delete process.env.DATA_DIR;
    else process.env.DATA_DIR = origData;
  }
});
