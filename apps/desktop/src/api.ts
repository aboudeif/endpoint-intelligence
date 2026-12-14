/**
 * Service access through the Tauri shell. In a plain browser (vite dev
 * without Tauri) or when the named pipe is unreachable, every call resolves
 * to a structured unavailable result — the UI shows that state explicitly
 * and never substitutes placeholder data.
 */
import { invoke } from '@tauri-apps/api/core';
import {
  GRAPH_DEPTH,
  GRAPH_QUERY_LIMIT,
  SERVICE_UNAVAILABLE,
  SUBSCRIBE_BATCH_LIMIT,
  TIMELINE_EVENT_LIMIT,
} from './constants';
import {
  normalizeAiStatusPayload,
  normalizeEvents,
  normalizeGraphNeighborhood,
  normalizeSearchPayload,
  normalizeStatusPayload,
  normalizeTimelinePayload,
} from './normalize';
import type {
  AiAskPayload,
  AiStatusPayload,
  ControlResult,
  GraphFilters,
  GraphNeighborhood,
  QueryKind,
  QueryResult,
  SearchPayload,
  StatusPayload,
  SubscribeBatch,
  TimelinePayload,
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
    return unavailable(
      'Desktop shell not present (browser dev mode); service pipe is only reachable from the Tauri app.',
    );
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
    return {
      ok: false,
      message: 'Desktop shell not present; control actions require the Tauri app and the service.',
    };
  }
  try {
    return await invoke<ControlResult>('control', { action, params, approval });
  } catch (err) {
    return { ok: false, message: err instanceof Error ? err.message : String(err) };
  }
}

async function mapped<T, U>(
  result: QueryResult<T>,
  map: (data: T) => U | null,
  malformed: string,
): Promise<QueryResult<U>> {
  if (!result.ok) return result;
  const data = map(result.data);
  if (data == null) return { ok: false, error: 'malformed_payload', message: malformed };
  return { ok: true, data };
}

export interface NeighborhoodOptions {
  filters?: GraphFilters;
  atMs?: number | null;
  limit?: number;
}

/** Typed wrappers over the generic query command. */
export const api = {
  status: async (): Promise<QueryResult<StatusPayload>> =>
    mapped(await query<unknown>('status'), normalizeStatusPayload, 'Malformed status payload.'),

  graphNeighborhood: async (
    centerEntityId: string,
    options: NeighborhoodOptions = {},
  ): Promise<QueryResult<GraphNeighborhood>> =>
    mapped(
      await query<unknown>('graph_neighborhood', {
        center_entity_id: centerEntityId,
        depth: GRAPH_DEPTH,
        relationship_kinds: options.filters?.relationshipKinds ?? [],
        entity_kinds: options.filters?.entityKinds ?? [],
        at_ms: options.atMs ?? 0,
        limit: options.limit ?? GRAPH_QUERY_LIMIT,
      }),
      normalizeGraphNeighborhood,
      'Malformed graph neighborhood payload.',
    ),

  timeline: async (): Promise<QueryResult<TimelinePayload>> =>
    mapped(
      await query<unknown>('timeline', { limit: TIMELINE_EVENT_LIMIT }),
      normalizeTimelinePayload,
      'Malformed timeline payload.',
    ),

  search: async (text: string): Promise<QueryResult<SearchPayload>> =>
    mapped(
      await query<unknown>('search', { text, limit: GRAPH_QUERY_LIMIT }),
      normalizeSearchPayload,
      'Malformed search payload.',
    ),

  aiStatus: async (): Promise<QueryResult<AiStatusPayload>> =>
    mapped(
      await query<unknown>('ai_status'),
      normalizeAiStatusPayload,
      'Malformed AI status payload.',
    ),

  aiAsk: (prompt: string, cloudConsent: boolean) =>
    query<AiAskPayload>('ai_ask', { prompt, cloud_consent: cloudConsent }),

  /**
   * One bounded IPC Subscribe cursor-replay batch through the Tauri
   * `subscribe_events` command (dedicated pipe connection; protocol v2
   * chunking/security preserved). The caller owns dedup, gap handling
   * and backpressure; `more` means the batch filled its bound.
   */
  subscribeEvents: async (cursor: string): Promise<QueryResult<SubscribeBatch>> => {
    if (!inTauri()) {
      return unavailable('Desktop shell not present; event subscription requires the Tauri app.');
    }
    try {
      const result = await invoke<QueryResult<{ events?: unknown; cursor?: unknown; more?: unknown }>>(
        'subscribe_events',
        { cursor, limit: SUBSCRIBE_BATCH_LIMIT },
      );
      if (!result || typeof result !== 'object' || !('ok' in result)) {
        return unavailable('Malformed subscribe response from desktop shell.');
      }
      if (!result.ok) return result;
      const events = normalizeEvents(result.data.events);
      const nextCursor =
        typeof result.data.cursor === 'string' && result.data.cursor
          ? result.data.cursor
          : (events.at(-1)?.event_id ?? cursor);
      return {
        ok: true,
        data: { events, cursor: nextCursor, more: result.data.more === true },
      };
    } catch (err) {
      return unavailable(err instanceof Error ? err.message : String(err));
    }
  },
};
