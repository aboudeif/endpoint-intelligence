import {
  REFRESH_FAILURE_BACKOFF_MULTIPLIER,
  REFRESH_FAILURE_INITIAL_BACKOFF_MS,
  REFRESH_FAILURE_MAX_BACKOFF_MS,
} from './constants';

/**
 * Polling guard for service refreshes.
 *
 * Alpha.2 let the 3-second interval start a new refresh even while the
 * previous one was still queued/running, and every query opened a fresh
 * pipe. When the service was slow or unavailable those refreshes piled up
 * and then executed as a reconnect burst. The UI now keeps at most one
 * refresh in flight (enforced in App) and backs off exponentially after
 * a failed status query; a manual refresh may bypass the backoff.
 */
export interface RefreshBackoffState {
  nextAllowedAt: number;
  delayMs: number;
}

export function initialRefreshBackoff(): RefreshBackoffState {
  return { nextAllowedAt: 0, delayMs: REFRESH_FAILURE_INITIAL_BACKOFF_MS };
}

export function canRefresh(state: RefreshBackoffState, now: number, force: boolean): boolean {
  return force || now >= state.nextAllowedAt;
}

export function recordRefreshFailure(
  state: RefreshBackoffState,
  now: number,
): RefreshBackoffState {
  return {
    nextAllowedAt: now + state.delayMs,
    delayMs: Math.min(
      state.delayMs * REFRESH_FAILURE_BACKOFF_MULTIPLIER,
      REFRESH_FAILURE_MAX_BACKOFF_MS,
    ),
  };
}

export function recordRefreshSuccess(): RefreshBackoffState {
  return initialRefreshBackoff();
}
