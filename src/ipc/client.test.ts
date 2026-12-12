import { describe, expect, it } from 'vitest';

import {
  formatBytes,
  formatDuration,
  mergeQueueItems,
  parseBackendError,
  summarizeQueue,
  type InspectedItem,
  type QueueRow,
} from './client';

describe('client pure helpers', () => {
  it('formats bytes and durations cleanly', () => {
    expect(formatBytes(null)).toBe('—');
    expect(formatBytes(512)).toBe('512 B');
    expect(formatBytes(2048)).toBe('2.0 KB');
    expect(formatBytes(1024 * 1024 * 1.5)).toBe('1.50 MB');

    expect(formatDuration(null)).toBe('');
    expect(formatDuration(450)).toBe('450 ms');
    expect(formatDuration(2340)).toBe('2.34 s');
  });

  it('merges inspected items without duplicating existing ids and updates status', () => {
    const existing: QueueRow[] = [
      {
        id: '/tmp/a.ofd',
        input: '/tmp/a.ofd',
        fileName: 'a.ofd',
        sourceSize: 100,
        output: '/tmp/a.pdf',
        action: 'convert',
        reason: 'target-missing',
        status: 'success',
        outputSize: 200,
      },
    ];
    const incoming: InspectedItem[] = [
      {
        id: '/tmp/a.ofd',
        input: '/tmp/a.ofd',
        fileName: 'a.ofd',
        sourceSize: 100,
        output: '/tmp/a.pdf',
        action: 'skip',
        reason: 'target-exists',
      },
      {
        id: '/tmp/b.ofd',
        input: '/tmp/b.ofd',
        fileName: 'b.ofd',
        sourceSize: 300,
        output: '/tmp/b.pdf',
        action: 'convert',
        reason: 'target-missing',
      },
    ];

    const merged = mergeQueueItems(existing, incoming);
    expect(merged).toHaveLength(2);
    expect(merged[0].status).toBe('skipped');
    expect(merged[0].outputSize).toBe(200);
    expect(merged[1].status).toBe('pending');

    const summary = summarizeQueue(merged);
    expect(summary).toEqual({
      total: 2,
      convert: 1,
      skipped: 1,
      success: 0,
      failed: 0,
    });
  });

  it('parses structured backend error JSON and falls back gracefully', () => {
    expect(parseBackendError('{"code":"INVALID_PATH","message":"bad path"}')).toBe(
      '[INVALID_PATH] bad path',
    );
    expect(parseBackendError('plain error text')).toBe('plain error text');
  });
});
