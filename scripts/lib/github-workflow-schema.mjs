import fs from 'node:fs';
import path from 'node:path';

function leadingSpaces(line) {
  let count = 0;
  while (count < line.length && line[count] === ' ') count += 1;
  return count;
}

function stripInlineComment(line) {
  let inSingle = false;
  let inDouble = false;
  for (let i = 0; i < line.length; i += 1) {
    const ch = line[i];
    if (ch === "'" && !inDouble) inSingle = !inSingle;
    else if (ch === '"' && !inSingle) inDouble = !inDouble;
    else if (ch === '#' && !inSingle && !inDouble && (i === 0 || /\s/.test(line[i - 1]))) {
      return line.slice(0, i);
    }
  }
  return line;
}

function unquote(value) {
  const t = value.trim();
  if (
    t.length >= 2 &&
    ((t.startsWith('"') && t.endsWith('"')) || (t.startsWith("'") && t.endsWith("'")))
  ) {
    return t.slice(1, -1);
  }
  return t;
}

function readBlockScalar(lines, startIdx, keyIndent) {
  const out = [];
  let baseIndent = null;
  let i = startIdx;
  while (i < lines.length) {
    const raw = lines[i];
    if (!raw.trim()) {
      out.push('');
      i += 1;
      continue;
    }
    const indent = leadingSpaces(raw);
    if (indent <= keyIndent) break;
    if (baseIndent === null) baseIndent = indent;
    out.push((raw.length >= baseIndent ? raw.slice(baseIndent) : raw.trimStart()).trimEnd());
    i += 1;
  }
  while (out.length > 0 && out.at(-1) === '') out.pop();
  return [out.join('\n'), i];
}

function classifyStepRunnable(kind, run) {
  if (kind === 'uses') return [false, 'github-action'];
  if (!run) return [false, 'empty-command'];
  const lower = run.toLowerCase();
  if (
    run.includes('${{ secrets.') ||
    lower.includes('wrangler') ||
    lower.includes('tauri build') ||
    lower.includes('cargo build --release') ||
    lower.includes('gh release') ||
    lower.includes('gitleaks') ||
    lower.includes('pnpm install --frozen-lockfile') ||
    lower.includes('touch -c')
  ) {
    return [false, 'ci-or-release-only'];
  }
  return [true, null];
}

const JOB_SUITE_MAP = {
  'ci:docker-check': 'docker',
  'ci:rust-check': 'core',
  'ci:secret-scan': 'secrets',
  'console-quality:frontend': 'console',
};

function parseStepBlock(lines, start, ordinal, defaultWd) {
  let name = null;
  let uses = null;
  let run = null;
  let workingDirectory = defaultWd ?? null;

  const firstBody = stripInlineComment(lines[start]).trim().replace(/^-/, '').trim();
  let i = start;

  const assignKv = (text, idx) => {
    if (text.startsWith('name:')) name = unquote(text.slice(5));
    else if (text.startsWith('uses:')) uses = unquote(text.slice(5));
    else if (text.startsWith('working-directory:')) workingDirectory = unquote(text.slice(18));
    else if (text.startsWith('run:')) {
      const val = text.slice(4).trim();
      if (['>', '>-', '|', '|-'].includes(val)) {
        const [block, nextIdx] = readBlockScalar(lines, idx + 1, 8);
        run = block;
        return nextIdx;
      }
      run = unquote(val);
    }
    return idx + 1;
  };

  if (firstBody) i = assignKv(firstBody, start);
  else i += 1;

  while (i < lines.length) {
    const raw = lines[i];
    const clean = stripInlineComment(raw).trimEnd();
    if (!clean.trim() || clean.trimStart().startsWith('#')) {
      i += 1;
      continue;
    }
    const indent = leadingSpaces(raw);
    const t = clean.trim();
    if (indent < 8 || (indent === 6 && t.startsWith('-'))) break;
    if (indent === 8) i = assignKv(t, i);
    else i += 1;
  }

  const kind = run === null ? 'uses' : 'run';
  const displayName =
    name ||
    (uses ? uses.split('@')[0] : null) ||
    (run ? run.split('\n')[0].trim() : null) ||
    `step-${ordinal}`;
  const [localRunnable, skipReason] = classifyStepRunnable(kind, run);

  return [
    {
      id: `step-${ordinal}`,
      kind,
      localRunnable,
      name: displayName,
      run,
      skipReason,
      uses,
      workingDirectory,
    },
    i,
  ];
}

function parseJobBlock(workflowId, jobId, lines, start) {
  let name = jobId;
  let runsOn = 'ubuntu-latest';
  const needs = [];
  let defaultWd = null;
  const steps = [];
  let inDefaults = false;
  let inSteps = false;
  let i = start;

  while (i < lines.length) {
    const raw = lines[i];
    const clean = stripInlineComment(raw).trimEnd();
    if (!clean.trim() || clean.trimStart().startsWith('#')) {
      i += 1;
      continue;
    }
    const indent = leadingSpaces(raw);
    if (indent <= 2) break;
    const t = clean.trim();

    if (indent === 4) {
      inDefaults = t === 'defaults:';
      inSteps = t === 'steps:';
      if (t.startsWith('name:')) name = unquote(t.slice(5));
      else if (t.startsWith('runs-on:')) runsOn = unquote(t.slice(8));
      else if (t.startsWith('needs:')) {
        for (const p of t.slice(6).trim().replaceAll(/[[\]]/g, '').split(',')) {
          const dep = unquote(p);
          if (dep) needs.push(dep);
        }
      }
      i += 1;
      continue;
    }

    if (inDefaults && indent >= 6 && t.startsWith('working-directory:')) {
      defaultWd = unquote(t.slice(18));
      i += 1;
      continue;
    }

    if (inSteps && indent === 6 && t.startsWith('-')) {
      const [step, nextIdx] = parseStepBlock(lines, i, steps.length + 1, defaultWd);
      steps.push(step);
      i = nextIdx;
      continue;
    }

    i += 1;
  }

  return [
    {
      id: jobId,
      localSuite: JOB_SUITE_MAP[`${workflowId}:${jobId}`] ?? null,
      name,
      needs,
      runsOn,
      steps,
      workingDirectory: defaultWd,
    },
    i,
  ];
}

export function parseWorkflowYaml(id, relFile, content) {
  const lines = content.split(/\r?\n/);
  let name = id;
  const triggers = [];
  const jobs = [];
  let section = null;

  for (let i = 0; i < lines.length; ) {
    const raw = lines[i];
    const clean = stripInlineComment(raw).trimEnd();
    if (!clean.trim() || clean.trimStart().startsWith('#')) {
      i += 1;
      continue;
    }
    const indent = leadingSpaces(raw);
    const t = clean.trim();

    if (indent === 0) {
      if (t.startsWith('name:')) {
        name = unquote(t.slice(5));
        section = null;
      } else if (t.startsWith('on:')) {
        const inline = t.slice(3).trim();
        if (inline) {
          for (const p of inline.replaceAll(/[[\]]/g, '').split(',')) {
            const k = unquote(p);
            if (k && !triggers.includes(k)) triggers.push(k);
          }
          section = null;
        } else {
          section = 'on';
        }
      } else if (t === 'jobs:') {
        section = 'jobs';
      } else {
        section = null;
      }
      i += 1;
      continue;
    }

    if (section === 'on' && indent === 2 && t.includes(':')) {
      const k = unquote(t.split(':')[0].replace(/^-/, '').trim());
      if (k && !triggers.includes(k)) triggers.push(k);
      i += 1;
    } else if (section === 'jobs' && indent === 2 && t.endsWith(':')) {
      const jobId = unquote(t.slice(0, -1));
      const [job, nextIdx] = parseJobBlock(id, jobId, lines, i + 1);
      jobs.push(job);
      i = nextIdx;
    } else {
      i += 1;
    }
  }

  const lower = id.toLowerCase();
  let category = 'ci';
  if (lower.includes('deploy')) category = 'deploy';
  else if (lower.includes('preview')) category = 'preview';
  else if (lower.includes('release') || jobs.some((j) => j.id === 'release')) category = 'release';

  return { category, file: relFile, id, jobs, name, triggers };
}

export function scanGithubWorkflows(repoRoot) {
  const dir = path.join(repoRoot, '.github', 'workflows');
  if (!fs.existsSync(dir) || !fs.statSync(dir).isDirectory()) return [];

  const schemas = fs
    .readdirSync(dir)
    .filter((file) => /\.ya?ml$/i.test(file))
    .sort()
    .map((file) => {
      const id = file.replace(/\.ya?ml$/i, '');
      const content = fs.readFileSync(path.join(dir, file), 'utf8');
      return parseWorkflowYaml(id, `.github/workflows/${file}`, content);
    });

  const order = { ci: 0, preview: 1, release: 2, deploy: 3 };
  schemas.sort((a, b) => order[a.category] - order[b.category] || a.id.localeCompare(b.id));

  if (fs.existsSync(path.join(repoRoot, 'scripts', 'check-glossary.mjs'))) {
    schemas.unshift({
      category: 'ci',
      file: 'scripts/check-glossary.mjs',
      id: 'glossary',
      jobs: [
        {
          id: 'check-glossary',
          localSuite: 'glossary',
          name: 'Glossary & Naming Check',
          needs: [],
          runsOn: 'local',
          steps: [
            {
              id: 'step-1',
              kind: 'run',
              localRunnable: true,
              name: 'check:glossary',
              run: 'node scripts/check-glossary.mjs',
              skipReason: null,
              uses: null,
              workingDirectory: null,
            },
          ],
          workingDirectory: null,
        },
      ],
      name: 'CI: glossary & naming',
      triggers: ['local', 'workflow_dispatch'],
    });
  }

  return schemas;
}

export function extractRunnableJobs(workflow, jobIdFilter = null) {
  if (workflow.category !== 'ci') return [];
  return workflow.jobs
    .filter((job) => !jobIdFilter || job.id === jobIdFilter)
    .map((job) => {
      const steps = [];
      for (const step of job.steps) {
        if (!step.localRunnable || !step.run) continue;
        const cmds = step.run
          .split(/\r?\n/)
          .map((c) => c.trim())
          .filter(Boolean);
        for (const cmd of cmds) {
          const label = cmd.startsWith('pnpm ') ? cmd.replace(/^pnpm\s+/, '') : step.name;
          steps.push([cmds.length > 1 ? label : step.name, cmd]);
        }
      }
      const wd = job.workingDirectory ? path.resolve(path.dirname('.'), job.workingDirectory) : null;
      return {
        cwdRel: job.workingDirectory ?? null,
        id: job.id,
        localSuite: job.localSuite ?? null,
        name: job.name,
        steps,
        wd,
      };
    })
    .filter((job) => job.steps.length > 0);
}

export function extractLocalStepsForSuite(workflows, suiteName) {
  const job = workflows.flatMap((w) => w.jobs).find((j) => j.localSuite === suiteName);
  if (!job) return null;
  const pairs = [];
  for (const step of job.steps) {
    if (!step.localRunnable || !step.run) continue;
    const cmds = step.run
      .split(/\r?\n/)
      .map((c) => c.trim())
      .filter(Boolean);
    for (const cmd of cmds) {
      const label = cmd.startsWith('pnpm ')
        ? cmd.replace(/^pnpm\s+/, '')
        : step.name;
      pairs.push([cmds.length > 1 ? label : step.name, cmd]);
    }
  }
  return pairs.length > 0 ? pairs : null;
}
