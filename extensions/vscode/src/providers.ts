import type {
  BrowserResponse,
  OperonClient,
  ProcessSummary,
  TaskRecord,
} from '@operon/sdk';

import * as vscode from 'vscode';

export type ProviderItem<T> = vscode.TreeItem & { data: T };

abstract class BaseOperonTreeProvider<T>
  implements vscode.TreeDataProvider<ProviderItem<T>>
{
  private readonly emitter = new vscode.EventEmitter<
    ProviderItem<T> | undefined | void
  >();
  protected items: T[] = [];
  protected loadError: string | undefined;

  readonly onDidChangeTreeData = this.emitter.event;

  get count(): number {
    return this.items.length;
  }

  getItems(): readonly T[] {
    return this.items;
  }

  getTreeItem(element: ProviderItem<T>): vscode.TreeItem {
    return element;
  }

  async refresh(): Promise<void> {
    try {
      this.items = await this.fetchItems();
      this.loadError = undefined;
    } catch (error: unknown) {
      this.items = [];
      this.loadError = error instanceof Error ? error.message : String(error);
    }
    this.emitter.fire();
  }

  getChildren(element?: ProviderItem<T>): ProviderItem<T>[] {
    if (element) return [];
    if (this.loadError) {
      const errorItem = new vscode.TreeItem(
        `Failed to load: ${this.loadError}`,
        vscode.TreeItemCollapsibleState.None,
      ) as ProviderItem<T>;
      errorItem.contextValue = 'error';
      errorItem.tooltip = this.loadError;
      errorItem.iconPath = new vscode.ThemeIcon(
        'error',
        new vscode.ThemeColor('errorForeground'),
      );
      return [errorItem];
    }
    return this.items.map((item) => this.toTreeItem(item));
  }

  protected abstract fetchItems(): Promise<T[]>;
  protected abstract toTreeItem(item: T): ProviderItem<T>;
}

export class ProfilesTreeProvider extends BaseOperonTreeProvider<BrowserResponse> {
  constructor(private readonly client: OperonClient) {
    super();
  }

  get runningCount(): number {
    return this.items.filter((item) => item.isRunning).length;
  }

  protected async fetchItems(): Promise<BrowserResponse[]> {
    return await this.client.browsers.list({ scope: 'workspace' });
  }

  protected toTreeItem(
    profile: BrowserResponse,
  ): ProviderItem<BrowserResponse> {
    const item = new vscode.TreeItem(
      profile.name,
      vscode.TreeItemCollapsibleState.None,
    ) as ProviderItem<BrowserResponse>;
    item.data = profile;
    item.contextValue = profile.isRunning ? 'profile-running' : 'profile-stopped';
    const descParts: string[] = [];
    if (profile.isRunning && profile.debuggingPort) {
      descParts.push(`:${profile.debuggingPort}`);
    } else if (profile.isRunning) {
      descParts.push('running');
    } else {
      descParts.push('Stopped');
    }
    if (profile.groupName) descParts.push(profile.groupName);
    item.description = descParts.join(' · ');
    item.tooltip = [
      `${profile.name} (${profile.id})`,
      `Status: ${profile.isRunning ? 'Running' : 'Stopped'}`,
      profile.debuggingPort ? `CDP Port: ${profile.debuggingPort}` : '',
      profile.wsUrl ? `WS: ${profile.wsUrl}` : '',
      profile.proxy ? `Proxy: ${profile.proxy}` : 'Proxy: Direct',
    ]
      .filter(Boolean)
      .join('\n');
    item.iconPath = profile.isRunning
      ? new vscode.ThemeIcon(
          'vm-running',
          new vscode.ThemeColor('testing.iconPassed'),
        )
      : new vscode.ThemeIcon('circle-slash');
    return item;
  }
}

export class TasksTreeProvider extends BaseOperonTreeProvider<TaskRecord> {
  constructor(private readonly client: OperonClient) {
    super();
  }

  protected async fetchItems(): Promise<TaskRecord[]> {
    return await this.client.tasks.list();
  }

  protected toTreeItem(task: TaskRecord): ProviderItem<TaskRecord> {
    const item = new vscode.TreeItem(
      task.title,
      vscode.TreeItemCollapsibleState.None,
    ) as ProviderItem<TaskRecord>;
    item.data = task;
    item.contextValue = 'task';
    item.description = `${task.status} · ${task.priority}`;
    item.tooltip = `${task.id}: ${task.title}\nStatus: ${task.status}\nPriority: ${task.priority}\nAssignee: ${task.assignee}`;
    item.iconPath = resolveTaskIcon(task.status);
    return item;
  }
}

function resolveTaskIcon(status: string): vscode.ThemeIcon {
  switch (status) {
    case 'done': {
      return new vscode.ThemeIcon(
        'pass-filled',
        new vscode.ThemeColor('testing.iconPassed'),
      );
    }
    case 'in progress': {
      return new vscode.ThemeIcon('sync~spin');
    }
    case 'canceled': {
      return new vscode.ThemeIcon('circle-slash');
    }
    default: {
      return new vscode.ThemeIcon('circle-outline');
    }
  }
}

export class ProcessesTreeProvider extends BaseOperonTreeProvider<ProcessSummary> {
  constructor(private readonly client: OperonClient) {
    super();
  }

  protected async fetchItems(): Promise<ProcessSummary[]> {
    return await this.client.system.listProcesses();
  }

  protected toTreeItem(
    proc: ProcessSummary,
  ): ProviderItem<ProcessSummary> {
    const item = new vscode.TreeItem(
      proc.label,
      vscode.TreeItemCollapsibleState.None,
    ) as ProviderItem<ProcessSummary>;
    item.data = proc;
    item.contextValue =
      proc.status === 'running' ? 'process-running' : 'process-done';
    item.description = proc.pid
      ? `${proc.status} · PID ${proc.pid}`
      : proc.status;
    item.tooltip = `${proc.label}\nCommand: ${proc.command}\nRun ID: ${proc.runId}\nStatus: ${proc.status}`;
    item.iconPath =
      proc.status === 'running'
        ? new vscode.ThemeIcon('loading~spin')
        : proc.status === 'succeeded'
          ? new vscode.ThemeIcon(
              'check',
              new vscode.ThemeColor('testing.iconPassed'),
            )
          : new vscode.ThemeIcon(
              'error',
              new vscode.ThemeColor('testing.iconFailed'),
            );
    return item;
  }
}
