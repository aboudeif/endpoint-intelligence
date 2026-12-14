import { Component, type ErrorInfo, type ReactNode } from 'react';
import { DEFAULT_LANGUAGE, LANGUAGES, STORAGE_KEYS, type Language } from '../constants';
import { directionFor, translate } from '../i18n';

interface ErrorBoundaryProps {
  children: ReactNode;
  onReset: () => void;
}

interface ErrorBoundaryState {
  error: Error | null;
  componentStack: string;
}

function storedLanguage(): Language {
  try {
    const value = localStorage.getItem(STORAGE_KEYS.language);
    return value && (LANGUAGES as readonly string[]).includes(value)
      ? (value as Language)
      : DEFAULT_LANGUAGE;
  } catch {
    return DEFAULT_LANGUAGE;
  }
}

/**
 * Last-resort render boundary: a frontend throw must surface an honest,
 * localized error state with details, never a blank white screen.
 */
export class ErrorBoundary extends Component<ErrorBoundaryProps, ErrorBoundaryState> {
  state: ErrorBoundaryState = { error: null, componentStack: '' };

  static getDerivedStateFromError(error: Error): Partial<ErrorBoundaryState> {
    return { error };
  }

  componentDidCatch(error: Error, info: ErrorInfo) {
    console.error('[endpoint-intelligence] interface render error', error, info.componentStack);
    this.setState({ componentStack: info.componentStack ?? '' });
  }

  render() {
    const { error, componentStack } = this.state;
    if (!error) return this.props.children;

    const lang = storedLanguage();
    const t = (key: Parameters<typeof translate>[1]) => translate(lang, key);
    return (
      <main className="error-boundary" dir={directionFor(lang)} role="alert">
        <section className="error-boundary-card">
          <h1>{t('frontendError')}</h1>
          <p>{t('frontendErrorBody')}</p>
          <button type="button" className="btn" onClick={this.props.onReset}>
            {t('reloadInterface')}
          </button>
          <details>
            <summary>{t('errorDetails')}</summary>
            <pre dir="ltr">
              {error.name}: {error.message}
              {error.stack ? `\n\n${error.stack}` : ''}
              {componentStack ? `\n\nComponent stack:${componentStack}` : ''}
            </pre>
          </details>
        </section>
      </main>
    );
  }
}
