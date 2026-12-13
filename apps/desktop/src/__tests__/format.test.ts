import { describe, expect, it } from 'vitest';
import {
  avatarHue,
  formatBytes,
  formatPercent,
  formatRate,
  formatTimeOfDay,
  initials,
} from '../format';

describe('formatting', () => {
  it('formats bytes with units', () => {
    expect(formatBytes(512)).toBe('512 B');
    expect(formatBytes(1536)).toBe('1.5 KB');
    expect(formatBytes(1.4 * 1024 ** 3)).toBe('1.4 GB');
    expect(formatBytes(null)).toBe('—');
    expect(formatBytes(undefined)).toBe('—');
  });

  it('formats rates and percents', () => {
    expect(formatRate(48 * 1024 ** 2)).toBe('48 MB/s');
    expect(formatPercent(12)).toBe('12%');
    expect(formatPercent(3.25)).toBe('3.3%');
    expect(formatPercent(null)).toBe('—');
  });

  it('formats time of day and tolerates bad input', () => {
    expect(formatTimeOfDay(null)).toBe('—');
    expect(formatTimeOfDay('not-a-date')).toBe('not-a-date');
    expect(formatTimeOfDay('2026-12-13T12:29:45')).toBe('12:29:45');
  });

  it('derives initials and stable hues', () => {
    expect(initials('chrome.exe')).toBe('CH');
    expect(initials('System')).toBe('SY');
    expect(avatarHue('chrome.exe')).toBe(avatarHue('chrome.exe'));
    expect(avatarHue('chrome.exe')).toBeGreaterThanOrEqual(0);
    expect(avatarHue('chrome.exe')).toBeLessThan(360);
  });
});
