import { describe, expect, it, vi } from 'vitest';

vi.mock('vscode', () => {
  class EventEmitter<T> {
    private listeners: Array<(e: T) => void> = [];
    event = (listener: (e: T) => void) => {
      this.listeners.push(listener);
      return { dispose: () => {} };
    };
    fire(data: T) {
      for (const l of this.listeners) l(data);
    }
  }
  class ThemeIcon {
    constructor(
      public readonly id: string,
      public readonly color?: unknown,
    ) {}
  }
  class ThemeColor {
    constructor(public readonly id: string) {}
  }
  class TreeItem {
    contextValue?: string;
    description?: string;
    iconPath?: unknown;
    tooltip?: string;
    constructor(
      public readonly label: string,
      public readonly collapsibleState: number,
    ) {}
  }
  return {
    EventEmitter,
    ThemeColor,
    ThemeIcon,
    TreeItem,
    TreeItemCollapsibleState: { Collapsed: 1, Expanded: 2, None: 0 },
  };
});

import type { OperonClient } from '../../../../console/packages/sdk/src/index';

import { buildMcpConfigPatch } from '../mcp';
import {
  ProcessesTreeProvider,
  ProfilesTreeProvider,
  TasksTreeProvider,
} from '../providers';

describe('operon vscode extension providers & mcp config', () => {
  it('maps browser profiles, tasks, and processes cleanly with context values', async () => {
    const client = {
      browsers: {
        list: vi.fn().mockResolvedValue([
          {
            debuggingPort: 9222,
            groupName: 'qa',
            id: 'prf_1',
            isRunning: true,
            name: 'QA Running',
            wsUrl: 'ws://127.0.0.1:9222/devtools/browser/1',
          },
          {
            id: 'prf_2',
            isRunning: false,
            name: 'Local Idle',
          },
        ]),
      },
      system: {
        listProcesses: vi.fn().mockResolvedValue([
          {
            command: 'cargo test',
            kind: 'ci',
            label: 'ci:core',
            latestSeq: 5,
            lineCount: 5,
            pid: 4321,
            runId: 'run-1',
            startedAt: '2026-12-02T00:00:00Z',
            status: 'running',
          },
        ]),
      },
      tasks: {
        list: vi.fn().mockResolvedValue([
          {
            assignee: 'linh',
            createdAt: '2026-12-02T00:00:00Z',
            favorite: true,
            id: 'TSK-1',
            label: 'bug',
            priority: 'high',
            progress: 50,
            status: 'in progress',
            title: 'Verify CDP attach',
            updatedAt: 'now',
            workspaceId: 'local-default',
          },
        ]),
      },
    } as unknown as OperonClient;

    const profiles = new ProfilesTreeProvider(client);
    await profiles.refresh();
    expect(profiles.runningCount).toBe(1);
    const profileItems = profiles.getChildren();
    expect(profileItems[0]?.contextValue).toBe('profile-running');
    expect(profileItems[0]?.description).toContain(':9222');
    expect(profileItems[1]?.contextValue).toBe('profile-stopped');

    const tasks = new TasksTreeProvider(client);
    await tasks.refresh();
    const taskItems = tasks.getChildren();
    expect(taskItems[0]?.label).toBe('Verify CDP attach');
    expect(taskItems[0]?.description).toBe('in progress · high');

    const procs = new ProcessesTreeProvider(client);
    await procs.refresh();
    const procItems = procs.getChildren();
    expect(procItems[0]?.contextValue).toBe('process-running');
    expect(procItems[0]?.description).toBe('running · PID 4321');
  });

  it('merges operon mcp stdio entry without overwriting existing mcp servers', () => {
    const updated = buildMcpConfigPatch(
      JSON.stringify({ servers: { github: { command: 'gh' } } }),
    );
    const parsed = JSON.parse(updated);
    expect(parsed.servers.github).toEqual({ command: 'gh' });
    expect(parsed.servers.operon).toEqual({
      args: ['mcp'],
      command: 'operon',
      type: 'stdio',
    });
  });
});
