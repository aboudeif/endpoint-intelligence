import { describe, expect, it } from 'vitest';
import { directionFor, MESSAGES, translate } from '../i18n';

describe('i18n', () => {
  it('has identical keys for English and Arabic', () => {
    expect(Object.keys(MESSAGES.ar).sort()).toEqual(Object.keys(MESSAGES.en).sort());
  });

  it('has no empty strings in either language', () => {
    for (const lang of ['en', 'ar'] as const) {
      for (const [key, value] of Object.entries(MESSAGES[lang])) {
        expect(value.trim(), `${lang}.${key}`).not.toBe('');
      }
    }
  });

  it('translates and reports direction', () => {
    expect(translate('en', 'navHome')).toBe('Home');
    expect(translate('ar', 'navHome')).not.toBe('Home');
    expect(directionFor('ar')).toBe('rtl');
    expect(directionFor('en')).toBe('ltr');
  });
});
