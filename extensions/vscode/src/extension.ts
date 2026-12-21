import type { BrowserResponse, ProcessSummary, TaskRecord } from '@operon/sdk';
import type { ProviderItem } from './providers';

import { existsSync, mkdirSync, readFileSync, writeFileSync } from 'node:fs';
import { homedir } from 'node:os';
import { join } from 'node:path';

import * as vscode from 'vscode';

import {
  createOperonClient,
  DEFAULT_GATEWAY_URL,
  subscribeOperonEvents,
} from '@operon/sdk';
import { buildMcpConfigPatch } from './mcp';
import {
  ProcessesTreeProvider,
  ProfilesTreeProvider,
  TasksTreeProvider,
} from './providers';

const TASK_STATUSES = ['backlog', 'todo', 'in progress', 'done', 'canceled'];

function readConfig() {
  const cfg = vscode.workspace.getConfiguration('operon');
  return {
    consoleUrl: cfg.get<string>('consoleUrl') || 'http://localhost:5320',
    gatewayUrl: cfg.get<string>('gatewayUrl') || DEFAULT_GATEWAY_URL,
  };
}

function readLocalGatewayToken(): string | undefined {
  const explicit = process.env.OPERON_GATEWAY_TOKEN?.trim();
  if (explicit) return explicit;

  const candidates: string[] = [];
  const dataDir = process.env.DATA_DIR?.trim();
  if (dataDir) {
    candidates.push(join(dataDir, 'gateway', 'gateway.token'));
  }
  const operonHome = process.env.OPERON_HOME?.trim();
  if (operonHome) {
    candidates.push(join(operonHome, 'gateway', 'gateway.token'));
  }
  candidates.push(join(homedir(), '.operon', 'gateway', 'gateway.token'));

  for (const file of candidates) {
    try {
      if (!existsSync(file)) continue;
      const raw = readFileSync(file, 'utf8').trim();
      if (raw) return raw;
    } catch {
      // ignore unreadable token path
    }
  }
  return undefined;
}

function isLoopbackUrl(raw: string): boolean {
  try {
    const parsed = new URL(raw);
    return (
      (parsed.protocol === 'http:' || parsed.protocol === 'https:') &&
      (parsed.hostname === '127.0.0.1' ||
        parsed.hostname === 'localhost' ||
        parsed.hostname === '[::1]' ||
        parsed.hostname === '::1')
    );
  } catch {
    return false;
  }
}

export function activate(context: vscode.ExtensionContext): void {
  const { consoleUrl, gatewayUrl } = readConfig();
  const gatewayToken = isLoopbackUrl(gatewayUrl)
    ? readLocalGatewayToken
    : undefined;
  const client = createOperonClient({
    baseUrl: gatewayUrl,
    token: gatewayToken,
  });

  const profilesProvider = new ProfilesTreeProvider(client);
  const tasksProvider = new TasksTreeProvider(client);
  const processesProvider = new ProcessesTreeProvider(client);

  const statusBar = vscode.window.createStatusBarItem(
    vscode.StatusBarAlignment.Left,
    100,
  );
  statusBar.command = 'operon.checkConnection';

  let gatewayHealthy = false;

  function renderStatusBar(reachable: boolean, runningCount: number) {
    gatewayHealthy = reachable;
    if (!reachable) {
      statusBar.text = '$(warning) Operon Unreachable';
      statusBar.tooltip = `Operon gateway unreachable at ${client.baseUrl}. Click to retry or copy startup command.`;
      statusBar.backgroundColor = new vscode.ThemeColor(
        'statusBarItem.warningBackground',
      );
    } else {
      statusBar.text =
        runningCount > 0
          ? `$(pulse) Operon · ${runningCount} running`
          : '$(pulse) Operon';
      statusBar.tooltip = `Operon gateway connected (${client.baseUrl})`;
      statusBar.backgroundColor = undefined;
    }
    statusBar.show();
  }

  async function refreshAll(): Promise<boolean> {
    try {
      await client.health();
      await Promise.all([
        profilesProvider.refresh(),
        tasksProvider.refresh(),
        processesProvider.refresh(),
      ]);
      renderStatusBar(true, profilesProvider.runningCount);
      return true;
    } catch {
      renderStatusBar(false, 0);
      return false;
    }
  }

  const sseAbort = new AbortController();
  const stopSse = subscribeOperonEvents({
    baseUrl: gatewayUrl,
    token: gatewayToken,
    onEvent: (event) => {
      const type = String(event.type || '');
      if (type.startsWith('browser_') || type.startsWith('driver_')) {
        void profilesProvider.refresh().then(() => {
          renderStatusBar(true, profilesProvider.runningCount);
        });
      } else if (type.startsWith('process_')) {
        void processesProvider.refresh();
      } else if (type.startsWith('task_')) {
        void tasksProvider.refresh();
      }
    },
    onStatusChange: (status) => {
      if (status === 'open') {
        void refreshAll();
      } else if (status === 'error') {
        renderStatusBar(false, 0);
      }
    },
    signal: sseAbort.signal,
  });

  // Never kill standalone gateway on VS Code exit (CONSTRAINTS.md Invariant P2)
  context.subscriptions.push(
    statusBar,
    { dispose: () => {
        sseAbort.abort();
        stopSse();
      } },
    vscode.window.registerTreeDataProvider('operon.profiles', profilesProvider),
    vscode.window.registerTreeDataProvider('operon.tasks', tasksProvider),
    vscode.window.registerTreeDataProvider(
      'operon.processes',
      processesProvider,
    ),
    vscode.commands.registerCommand('operon.refresh', async () => {
      await refreshAll();
    }),
    vscode.commands.registerCommand('operon.checkConnection', async () => {
      const ok = await refreshAll();
      if (ok) {
        void vscode.window.showInformationMessage(
          `Operon gateway connected (${client.baseUrl}).`,
        );
        return;
      }
      const pick = await vscode.window.showWarningMessage(
        `Operon gateway is unreachable at ${client.baseUrl}. Start it locally to manage sandboxes.`,
        'Copy `operon` command',
        'Retry',
      );
      if (pick === 'Copy `operon` command') {
        await vscode.env.clipboard.writeText('operon');
        void vscode.window.showInformationMessage(
          'Copied `operon` command to clipboard.',
        );
      } else if (pick === 'Retry') {
        await refreshAll();
      }
    }),
    vscode.commands.registerCommand(
      'operon.launchProfile',
      async (node?: ProviderItem<BrowserResponse>) => {
        const target = node?.data ?? (await pickProfile(profilesProvider));
        if (!target) return;
        try {
          const started = await client.browsers.startSession(target.id);
          await profilesProvider.refresh();
          renderStatusBar(true, profilesProvider.runningCount);
          const portInfo = started.debuggingPort
            ? ` (CDP :${started.debuggingPort})`
            : '';
          void vscode.window.showInformationMessage(
            `Launched ${target.name}${portInfo}.`,
          );
        } catch (error: unknown) {
          showError(error);
        }
      },
    ),
    vscode.commands.registerCommand(
      'operon.stopProfile',
      async (node?: ProviderItem<BrowserResponse>) => {
        const target = node?.data ?? (await pickProfile(profilesProvider, true));
        if (!target) return;
        try {
          await client.browsers.stopSession(target.id);
          await profilesProvider.refresh();
          renderStatusBar(true, profilesProvider.runningCount);
        } catch (error: unknown) {
          showError(error);
        }
      },
    ),
    vscode.commands.registerCommand(
      'operon.copyCdpUrl',
      async (node?: ProviderItem<BrowserResponse>) => {
        const target = node?.data;
        if (!target?.wsUrl) {
          void vscode.window.showWarningMessage(
            'No active CDP WebSocket URL for this profile.',
          );
          return;
        }
        await vscode.env.clipboard.writeText(target.wsUrl);
        void vscode.window.showInformationMessage(
          `Copied CDP URL for ${target.name}.`,
        );
      },
    ),
    vscode.commands.registerCommand('operon.killAllSessions', async () => {
      if (!gatewayHealthy) {
        void vscode.window.showWarningMessage('Operon gateway is unreachable.');
        return;
      }
      const confirm = await vscode.window.showWarningMessage(
        'Stop all running Operon browser sessions?',
        { modal: true },
        'Stop All',
      );
      if (confirm !== 'Stop All') return;
      try {
        await client.browsers.killAllSessions();
        await profilesProvider.refresh();
        renderStatusBar(true, profilesProvider.runningCount);
      } catch (error: unknown) {
        showError(error);
      }
    }),
    vscode.commands.registerCommand(
      'operon.toggleTaskStatus',
      async (node?: ProviderItem<TaskRecord>) => {
        const task = node?.data;
        if (!task) return;
        const picked = await vscode.window.showQuickPick(TASK_STATUSES, {
          placeHolder: `Select new status for "${task.title}" (current: ${task.status})`,
        });
        if (!picked || picked === task.status) return;
        try {
          await client.tasks.bulkUpdate({ ids: [task.id], status: picked });
          await tasksProvider.refresh();
        } catch (error: unknown) {
          showError(error);
        }
      },
    ),
    vscode.commands.registerCommand(
      'operon.stopProcess',
      async (node?: ProviderItem<ProcessSummary>) => {
        const proc = node?.data;
        if (!proc) return;
        try {
          await client.system.stopProcess(proc.runId);
          await processesProvider.refresh();
        } catch (error: unknown) {
          showError(error);
        }
      },
    ),
    vscode.commands.registerCommand('operon.configureMcp', async () => {
      const folder = vscode.workspace.workspaceFolders?.[0];
      if (!folder) {
        void vscode.window.showWarningMessage(
          'Open a workspace folder first to write .vscode/mcp.json.',
        );
        return;
      }
      const vscodeDir = join(folder.uri.fsPath, '.vscode');
      const mcpPath = join(vscodeDir, 'mcp.json');
      const existing = existsSync(mcpPath)
        ? readFileSync(mcpPath, 'utf8')
        : undefined;
      let patched: string;
      try {
        patched = buildMcpConfigPatch(existing);
      } catch (error: unknown) {
        showError(error);
        return;
      }
      mkdirSync(vscodeDir, { recursive: true });
      writeFileSync(mcpPath, patched, 'utf8');
      const doc = await vscode.workspace.openTextDocument(mcpPath);
      await vscode.window.showTextDocument(doc);
      void vscode.window.showInformationMessage(
        'Configured Operon MCP server (`operon mcp`) in .vscode/mcp.json.',
      );
    }),
    vscode.commands.registerCommand('operon.openConsole', async () => {
      const uri = vscode.Uri.parse(consoleUrl);
      if (uri.scheme !== 'http' && uri.scheme !== 'https') {
        void vscode.window.showErrorMessage(
          `Operon: Refusing to open unsafe console URL scheme "${uri.scheme}".`,
        );
        return;
      }
      await vscode.env.openExternal(uri);
    }),
  );

  void refreshAll();
}

export function deactivate(): void {
  // All subscriptions and SSE AbortController are cleaned up via context.subscriptions
}

async function pickProfile(
  provider: ProfilesTreeProvider,
  onlyRunning = false,
): Promise<BrowserResponse | undefined> {
  const candidates = provider
    .getItems()
    .filter((p) => (onlyRunning ? p.isRunning : !p.isRunning));
  if (candidates.length === 0) return undefined;
  const picked = await vscode.window.showQuickPick(
    candidates.map((p) => ({ description: p.id, label: p.name, profile: p })),
    { placeHolder: onlyRunning ? 'Select session to stop' : 'Select profile' },
  );
  return picked?.profile;
}

function showError(error: unknown) {
  const msg = error instanceof Error ? error.message : String(error);
  void vscode.window.showErrorMessage(`Operon: ${msg}`);
}
