import { describe, expect, it, vi } from 'vitest';
import { formatBytes, formatUptime, safeHttpUrl, truncateMiddle } from './safeUrl';
import { copyTextToClipboard } from './clipboard';

describe('safeHttpUrl', () => {
  it('accepts absolute http/https URLs only', () => {
    expect(safeHttpUrl('https://example.org/a/b')).toBe('https://example.org/a/b');
    expect(safeHttpUrl('http://example.org')).toBe('http://example.org/');
    expect(safeHttpUrl('  https://example.org/x  ')).toBe('https://example.org/x');
  });

  it('rejects script/data/file/relative and malformed URLs', () => {
    for (const bad of [
      'javascript:alert(1)',
      'JaVaScRiPt:alert(1)',
      'data:text/html,<script>alert(1)</script>',
      'vbscript:msgbox(1)',
      'file:///etc/passwd',
      '/relative/path',
      'example.org/no-scheme',
      'https://',
      'java\nscript:alert(1)',
      'https://example.org/\u0000null',
      '',
      null,
      undefined,
      42,
    ]) {
      expect(safeHttpUrl(bad), String(bad)).toBeNull();
    }
  });
});

describe('formatting helpers', () => {
  it('truncates in the middle with an ellipsis', () => {
    const long = 'edid:sha256:' + 'a'.repeat(64);
    const truncated = truncateMiddle(long, 20);
    expect(truncated.length).toBe(20);
    expect(truncated).toContain('…');
    expect(truncated.startsWith('edid:')).toBe(true);
    expect(truncateMiddle('short', 20)).toBe('short');
  });

  it('formats bytes and uptime defensively', () => {
    expect(formatBytes(512)).toBe('512 B');
    expect(formatBytes(2048)).toBe('2.0 KiB');
    expect(formatBytes(-5)).toBe('0 B');
    expect(formatBytes(Number.NaN)).toBe('0 B');
    expect(formatUptime(0)).toBe('0s');
    expect(formatUptime(125)).toBe('2m 5s');
    expect(formatUptime(3725)).toBe('1h 2m 5s');
  });
});

describe('copyTextToClipboard', () => {
  it('uses the async clipboard API when available', async () => {
    const writeText = vi.fn(async () => {});
    Object.defineProperty(navigator, 'clipboard', {
      value: { writeText },
      configurable: true,
    });
    await expect(copyTextToClipboard('hello', document)).resolves.toBe(true);
    expect(writeText).toHaveBeenCalledWith('hello');
  });

  it('falls back to execCommand and reports failure when unavailable', async () => {
    const doc = document.implementation.createHTMLDocument('fallback');
    const execCommand = vi.fn(() => true);
    (doc as Document & { execCommand?: unknown }).execCommand = execCommand;
    await expect(copyTextToClipboard('/tmp/archive.tar.gz', doc)).resolves.toBe(true);
    expect(execCommand).toHaveBeenCalledWith('copy');

    const badDoc = document.implementation.createHTMLDocument('fail');
    (badDoc as Document & { execCommand?: unknown }).execCommand = () => false;
    await expect(copyTextToClipboard('x', badDoc)).resolves.toBe(false);
  });
});
