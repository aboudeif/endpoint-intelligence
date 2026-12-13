import { describe, expect, it } from 'vitest';
import { buildPrompt } from '../prompt';
import { filterEvents } from '../timeline';
import type { ConnectionRecord, EventEnvelope, ProcessInstance } from '../types';

const process: ProcessInstance = {
  instance_id: 'inst-1',
  pid: 8640,
  parent_pid: 6420,
  name: 'chrome.exe',
  path: 'C:\\Program Files\\Google\\Chrome\\Application\\chrome.exe',
  command_line: '"chrome.exe" --type=browser',
  signer: 'Google LLC',
  cpu_percent: 12,
  memory_bytes: 1503238553,
  disk_read_bps: 0,
  disk_write_bps: 0,
  net_rx_bps: 0,
  net_tx_bps: 0,
  status: 'running',
};

const connection: ConnectionRecord = {
  id: 'c1',
  process_instance_id: 'inst-1',
  pid: 8640,
  protocol: 'tcp',
  local_addr: '192.168.1.10',
  local_port: 51000,
  remote_addr: '142.250.184.78',
  remote_port: 443,
  state: 'established',
  bytes_sent: 100,
  bytes_received: 200,
};

const event: EventEnvelope = {
  schema_version: '1',
  event_id: 'evt-1',
  event_type: 'dns_query',
  occurred_at: '2026-12-13T12:19:07Z',
  process_instance_id: 'inst-1',
  payload: { query: 'example.com' },
};

describe('buildPrompt', () => {
  it('includes process evidence, connections and event IDs', () => {
    const prompt = buildPrompt('en', process, [connection], [event]);
    expect(prompt).toContain('chrome.exe');
    expect(prompt).toContain('142.250.184.78:443');
    expect(prompt).toContain('[evt-1]');
    expect(prompt).toContain('dns_query');
  });

  it('excludes evidence belonging to other processes', () => {
    const other: EventEnvelope = { ...event, event_id: 'evt-2', process_instance_id: 'other' };
    const prompt = buildPrompt('en', process, [], [other]);
    expect(prompt).not.toContain('evt-2');
  });

  it('states honestly when nothing was observed', () => {
    const prompt = buildPrompt('en', null, [], []);
    expect(prompt).toContain('None observed.');
  });
});

describe('filterEvents', () => {
  it('filters by timeline tab category', () => {
    const fileEvent: EventEnvelope = { ...event, event_id: 'evt-3', event_type: 'file_write' };
    expect(filterEvents([event, fileEvent], 'dns')).toEqual([event]);
    expect(filterEvents([event, fileEvent], 'files')).toEqual([fileEvent]);
    expect(filterEvents([event, fileEvent], 'timeline')).toHaveLength(2);
    expect(filterEvents([event, fileEvent], 'packets')).toEqual([]);
  });
});
