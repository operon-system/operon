export interface McpConfigFile {
  servers?: Record<
    string,
    {
      args?: string[];
      command: string;
      type?: string;
    }
  >;
  [key: string]: unknown;
}

/**
 * Safely merge `{ servers: { operon: { type: 'stdio', command: 'operon', args: ['mcp'] } } }`
 * into existing `.vscode/mcp.json` content without clobbering user servers.
 */
export function buildMcpConfigPatch(existingRaw?: string): string {
  let doc: McpConfigFile = {};
  if (existingRaw?.trim()) {
    const parsed = JSON.parse(existingRaw) as unknown;
    if (parsed && typeof parsed === 'object' && !Array.isArray(parsed)) {
      doc = parsed as McpConfigFile;
    }
  }

  const servers =
    doc.servers && typeof doc.servers === 'object' ? { ...doc.servers } : {};

  servers.operon = {
    args: ['mcp'],
    command: 'operon',
    type: 'stdio',
  };

  return `${JSON.stringify({ ...doc, servers }, null, 2)}\n`;
}
