/**
 * Local AI prompt builder: assembles an evidence-cited prompt from the
 * selected process, its connections and its observed events. Pure/tested.
 */
import { translate } from './i18n';
import type { Language } from './constants';
import type { ConnectionRecord, EventEnvelope, ProcessInstance } from './types';

const MAX_PROMPT_EVENTS = 25;
const MAX_PROMPT_CONNECTIONS = 25;

export function buildPrompt(
  lang: Language,
  process: ProcessInstance | null,
  connections: ConnectionRecord[],
  events: EventEnvelope[],
): string {
  const t = (key: Parameters<typeof translate>[1]) => translate(lang, key);
  const lines: string[] = [t('promptIntro'), ''];

  lines.push(`## ${t('promptProcess')}`);
  if (process) {
    lines.push(
      `- name: ${process.name}`,
      `- pid: ${process.pid}`,
      `- instance_id: ${process.instance_id}`,
      `- path: ${process.path ?? 'unknown'}`,
      `- command_line: ${process.command_line ?? 'unknown'}`,
      `- signer: ${process.signer ?? 'unknown'}`,
      `- user: ${process.user ?? 'unknown'}`,
      `- integrity: ${process.integrity ?? 'unknown'}`,
      `- started_at: ${process.started_at ?? 'unknown'}`,
      `- cpu_percent: ${process.cpu_percent}`,
      `- memory_bytes: ${process.memory_bytes}`,
    );
  } else {
    lines.push(t('none'));
  }

  lines.push('', `## ${t('promptConnections')}`);
  const relevantConnections = process
    ? connections.filter((c) => c.process_instance_id === process.instance_id || c.pid === process.pid)
    : connections;
  if (relevantConnections.length === 0) {
    lines.push(t('none'));
  } else {
    for (const conn of relevantConnections.slice(0, MAX_PROMPT_CONNECTIONS)) {
      lines.push(
        `- ${conn.protocol} ${conn.local_addr}:${conn.local_port} -> ${conn.remote_addr}:${conn.remote_port} state=${conn.state} sent=${conn.bytes_sent} received=${conn.bytes_received}`,
      );
    }
  }

  lines.push('', `## ${t('promptEvents')}`);
  const relevantEvents = process
    ? events.filter((e) => e.process_instance_id === process.instance_id)
    : events;
  if (relevantEvents.length === 0) {
    lines.push(t('none'));
  } else {
    for (const event of relevantEvents.slice(0, MAX_PROMPT_EVENTS)) {
      lines.push(
        `- [${event.event_id}] ${event.occurred_at} ${event.event_type} ${JSON.stringify(event.payload)}`,
      );
    }
  }

  lines.push('', t('promptQuestion'));
  return lines.join('\n');
}
