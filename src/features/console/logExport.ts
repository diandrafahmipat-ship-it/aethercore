import type { ConsoleLogLine, ServerSummary } from '../../services/types';

export const APP_VERSION = '1.0.13';

/**
 * Formats a structured diagnostic log bundle (header metadata + newline-separated log lines)
 * so users can paste an entire readable bug report in one click.
 */
export function formatDiagnosticLogReport(
  server: ServerSummary,
  logs: ConsoleLogLine[],
  onlyErrors = false,
): string {
  const selected = onlyErrors
    ? logs.filter((l) => l.level === 'ERROR' || l.level === 'WARN')
    : logs;

  const header = [
    `=== AetherCore v${APP_VERSION} Diagnostic Log Report ===`,
    `Server      : ${server.instance.name} (${server.instance.slug})`,
    `Engine      : ${server.instance.engine} ${server.instance.minecraftVersion}`,
    `Status      : ${server.status}`,
    `Ports       : Java TCP :${server.instance.network.javaPort} | Bedrock UDP :${server.instance.crossplay.bedrockPort}`,
    `Cross-Play  : ${server.instance.crossplay.enabled ? 'Enabled' : 'Disabled'} | Online Mode: ${server.instance.crossplay.onlineMode}`,
    `Exported At : ${new Date().toISOString()}`,
    `Lines       : ${selected.length}${onlyErrors ? ' (WARN/ERROR only)' : ` / ${logs.length} total`}`,
    '====================================================',
  ].join('\n');

  const body = selected
    .map((line) => `[${line.timestamp.slice(11, 19)}] [${line.level}] ${line.clean}`)
    .join('\n');

  return body ? `${header}\n${body}` : `${header}\n(No log lines recorded yet)`;
}

/**
 * Copies text to clipboard using Clipboard API with a DOM textarea fallback
 * so 1-click copy remains reliable on Linux WebKitGTK, Windows WebView2, and macOS WKWebView.
 */
export async function copyTextWithFallback(text: string): Promise<boolean> {
  try {
    if (typeof navigator !== 'undefined' && navigator.clipboard?.writeText) {
      await navigator.clipboard.writeText(text);
      return true;
    }
  } catch {
    // Fall through to execCommand fallback
  }

  try {
    if (typeof document === 'undefined') return false;
    const area = document.createElement('textarea');
    area.value = text;
    area.setAttribute('readonly', 'true');
    area.style.position = 'fixed';
    area.style.left = '-9999px';
    area.style.top = '0';
    document.body.appendChild(area);
    area.select();
    const ok = document.execCommand('copy');
    document.body.removeChild(area);
    return ok;
  } catch {
    return false;
  }
}
