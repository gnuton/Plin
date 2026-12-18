// Rendering guards for untrusted feed metadata. All API strings are rendered
// as text by Svelte; URLs only become links when they parse as absolute
// http/https URLs.

export function safeHttpUrl(raw: unknown): string | null {
  if (typeof raw !== 'string') {
    return null;
  }
  const value = raw.trim();
  if (!value || /[\u0000-\u001F\u007F]/.test(value)) {
    return null;
  }
  let parsed: URL;
  try {
    parsed = new URL(value);
  } catch {
    return null;
  }
  if (parsed.protocol !== 'http:' && parsed.protocol !== 'https:') {
    return null;
  }
  if (!parsed.hostname) {
    return null;
  }
  return parsed.href;
}

export function truncateMiddle(value: unknown, maxLength = 28): string {
  const text = String(value ?? '');
  if (maxLength < 3 || text.length <= maxLength) {
    return text;
  }
  const side = Math.floor((maxLength - 1) / 2);
  const left = maxLength - 1 - side;
  return `${text.slice(0, left)}…${text.slice(text.length - side)}`;
}

export function formatBytes(value: unknown): string {
  const bytes = typeof value === 'number' && Number.isFinite(value) ? Math.max(0, value) : 0;
  if (bytes < 1024) {
    return `${bytes} B`;
  }
  const units = ['KiB', 'MiB', 'GiB', 'TiB'];
  let amount = bytes;
  let unit = 'B';
  for (const candidate of units) {
    amount /= 1024;
    unit = candidate;
    if (amount < 1024) {
      break;
    }
  }
  return `${amount.toFixed(amount >= 100 ? 0 : 1)} ${unit}`;
}

export function formatUptime(seconds: unknown): string {
  const total = typeof seconds === 'number' && Number.isFinite(seconds) ? Math.max(0, Math.floor(seconds)) : 0;
  const hours = Math.floor(total / 3600);
  const minutes = Math.floor((total % 3600) / 60);
  const secs = total % 60;
  if (hours > 0) {
    return `${hours}h ${minutes}m ${secs}s`;
  }
  if (minutes > 0) {
    return `${minutes}m ${secs}s`;
  }
  return `${secs}s`;
}
