import { describe, expect, it } from 'vitest';
import {
  canRefresh,
  initialRefreshBackoff,
  recordRefreshFailure,
  recordRefreshSuccess,
} from '../refreshPolicy';
import {
  REFRESH_FAILURE_INITIAL_BACKOFF_MS,
  REFRESH_FAILURE_MAX_BACKOFF_MS,
} from '../constants';

describe('refresh backoff', () => {
  it('blocks automatic refresh until the delay expires but allows manual refresh', () => {
    const failed = recordRefreshFailure(initialRefreshBackoff(), 1_000);
    expect(canRefresh(failed, 1_000, false)).toBe(false);
    expect(canRefresh(failed, 1_000 + REFRESH_FAILURE_INITIAL_BACKOFF_MS, false)).toBe(true);
    expect(canRefresh(failed, 1_000, true)).toBe(true);
  });

  it('doubles up to the cap and resets after success', () => {
    let state = initialRefreshBackoff();
    for (let i = 0; i < 10; i += 1) state = recordRefreshFailure(state, 0);
    expect(state.delayMs).toBe(REFRESH_FAILURE_MAX_BACKOFF_MS);
    expect(recordRefreshSuccess()).toEqual(initialRefreshBackoff());
  });
});
