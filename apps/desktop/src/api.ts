/**
 * Service access through the Tauri shell. In a plain browser (vite dev
 * without Tauri) or when the named pipe is unreachable, every call resolves
 * to a structured unavailable result — the UI shows that state explicitly
 * and never substitutes placeholder data.
 */
import { invoke } from '@tauri-apps/api/core';
import { SERVICE_UNAVAILABLE } from './constants';
import type {
  AiAskPayload,
  AiStatusPayload,
  ConnectionsPayload,
  ControlResult,
  DetectionsPayload,
  FilesPayload,
  InvestigationsPayload,
  PoliciesPayload,
  ProcessDetailsPayload,
  QueryKind,
  QueryResult,
  RegistryPayload,
  ResourcesPayload,
  SearchPayload,
  ServicesPayload,
  StatusPayload,
  TimelinePayload,
  TopologyPayload,
} from './types';

function inTauri(): boolean {
  return typeof window !== 'undefined' && '__TAURI_INTERNALS__' in window;
}

function unavailable<T>(message: string): QueryResult<T> {
  return { ok: false, error: SERVICE_UNAVAILABLE, message };
}

export async function query<T>(
  kind: QueryKind,
  params: Record<string, unknown> = {},
): Promise<QueryResult<T>> {
  if (!inTauri()) {
    return unavailable('Desktop shell not present (browser dev mode); service pipe is only reachable from the Tauri app.');
  }
  try {
    const result = await invoke<QueryResult<T>>('query', { kind, params });
    if (result && typeof result === 'object' && 'ok' in result) return result;
    return unavailable('Malformed response from desktop shell.');
  } catch (err) {
    return unavailable(err instanceof Error ? err.message : String(err));
  }
}

export async function control(
  action: string,
  params: Record<string, unknown>,
  approval: boolean,
): Promise<ControlResult> {
  if (!inTauri()) {
    return { ok: false, message: 'Desktop shell not present; control actions require the Tauri app and the service.' };
  }
  try {
    return await invoke<ControlResult>('control', { action, params, approval });
  } catch (err) {
    return { ok: false, message: err instanceof Error ? err.message : String(err) };
  }
}

/* Typed wrappers over the generic query command. */
export const api = {
  status: () => query<StatusPayload>('status'),
  topology: () => query<TopologyPayload>('topology'),
  processDetails: (instanceId: string) =>
    query<ProcessDetailsPayload>('process_details', { instance_id: instanceId }),
  timeline: () => query<TimelinePayload>('timeline'),
  connections: () => query<ConnectionsPayload>('connections'),
  files: () => query<FilesPayload>('files'),
  registry: () => query<RegistryPayload>('registry'),
  services: () => query<ServicesPayload>('services'),
  resources: () => query<ResourcesPayload>('resources'),
  detections: () => query<DetectionsPayload>('detections'),
  investigations: () => query<InvestigationsPayload>('investigations'),
  aiStatus: () => query<AiStatusPayload>('ai_status'),
  policies: () => query<PoliciesPayload>('policies'),
  search: (text: string) => query<SearchPayload>('search', { text }),
  aiAsk: (prompt: string, cloudConsent: boolean) =>
    query<AiAskPayload>('ai_ask', { prompt, cloud_consent: cloudConsent }),
};
