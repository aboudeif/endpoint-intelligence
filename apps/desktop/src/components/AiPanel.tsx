import { useMemo, useState } from 'react';
import { AI_PROMPT_ROWS, type Language } from '../constants';
import { entityDisplayLabel } from '../graph';
import { translate } from '../i18n';
import { buildAiContext, type AiAction } from '../prompt';
import type { EventEnvelope, GraphNeighborhood, GraphRelationship } from '../types';

export interface AiPanelProps {
  lang: Language;
  graph: GraphNeighborhood;
  selectedRelationship: GraphRelationship | null;
  events: EventEnvelope[];
  cloudConsent: boolean;
  onCloudConsent: (consent: boolean) => void;
  onAsk: (prompt: string, cloud: boolean) => Promise<string | null>;
  onClose: () => void;
}

/**
 * Contextual AI sheet (Task J): opened from the bottom toolbar, never a
 * permanent panel. Context is the focused graph; observation vs
 * inference is separated; cloud requires explicit consent.
 */
export function AiPanel(props: AiPanelProps) {
  const { lang, graph, selectedRelationship, events } = props;
  const t = (key: Parameters<typeof translate>[1]) => translate(lang, key);
  const [action, setAction] = useState<AiAction>('explain_node');
  const [showPrompt, setShowPrompt] = useState(false);
  const [copied, setCopied] = useState(false);
  const [answer, setAnswer] = useState<string | null>(null);
  const [askFailed, setAskFailed] = useState(false);
  const [asking, setAsking] = useState(false);

  const context = useMemo(
    () => buildAiContext(lang, graph, selectedRelationship, events, action),
    [lang, graph, selectedRelationship, events, action],
  );

  const ask = async (cloud: boolean) => {
    setAsking(true);
    setAskFailed(false);
    setAnswer(null);
    const result = await props.onAsk(context.prompt, cloud);
    setAsking(false);
    if (result == null) setAskFailed(true);
    else setAnswer(result);
  };

  return (
    <section className="sheet ai-sheet" aria-label={t('aiTitle')}>
      <div className="sheet-head">
        <strong>{t('aiTitle')}</strong>
        <span className="sheet-subtitle" dir="auto">
          {t('aiContext')}: {entityDisplayLabel(graph.center, lang)}
        </span>
        <span className="time-rail-spacer" />
        <button type="button" className="btn btn-small" onClick={props.onClose} aria-label={t('close')}>
          ×
        </button>
      </div>

      <div className="ai-actions">
        <button
          type="button"
          className={`btn btn-small${action === 'explain_node' ? ' is-active' : ''}`}
          onClick={() => setAction('explain_node')}
        >
          {t('aiExplainNode')}
        </button>
        <button
          type="button"
          className={`btn btn-small${action === 'explain_relationship' ? ' is-active' : ''}`}
          disabled={!selectedRelationship}
          title={!selectedRelationship ? t('aiNoRelationship') : undefined}
          onClick={() => setAction('explain_relationship')}
        >
          {t('aiExplainRelationship')}
        </button>
        <button
          type="button"
          className={`btn btn-small${action === 'analyze_behavior' ? ' is-active' : ''}`}
          onClick={() => setAction('analyze_behavior')}
        >
          {t('aiAnalyzeBehavior')}
        </button>
        <button
          type="button"
          className="btn btn-small"
          onClick={() => setShowPrompt((value) => !value)}
        >
          {t('aiGeneratePrompt')}
        </button>
        <button
          type="button"
          className="btn btn-small"
          onClick={async () => {
            try {
              await navigator.clipboard.writeText(context.prompt);
              setCopied(true);
            } catch {
              setShowPrompt(true);
            }
          }}
        >
          {t('aiCopyPrompt')}
        </button>
      </div>
      {copied ? <p className="sheet-note">{t('aiPromptCopied')}</p> : null}
      {!selectedRelationship ? <p className="sheet-note">{t('aiNoRelationship')}</p> : null}

      <div className="ai-context-grid">
        <div>
          <h3>{t('aiObservations')}</h3>
          <ul>
            {context.observations.slice(0, 8).map((line) => (
              <li key={line} dir="auto">
                {line.replace(/^- /, '')}
              </li>
            ))}
          </ul>
        </div>
        <div>
          <h3>{t('aiInferences')}</h3>
          <ul>
            {(context.inferences.length ? context.inferences : [t('none')])
              .slice(0, 8)
              .map((line) => (
                <li key={line} dir="auto">
                  {line.replace(/^- /, '')}
                </li>
              ))}
          </ul>
        </div>
        <div>
          <h3>{t('aiLimitations')}</h3>
          <ul>
            {(context.limitations.length ? context.limitations : [t('none')]).map((line) => (
              <li key={line} dir="auto">
                {line}
              </li>
            ))}
          </ul>
        </div>
      </div>

      {showPrompt ? (
        <label className="ai-prompt-label">
          {t('promptTitle')}
          <textarea className="ai-prompt" dir="auto" readOnly value={context.prompt} rows={AI_PROMPT_ROWS} />
        </label>
      ) : null}

      <div className="ai-ask-row">
        <button
          type="button"
          className="btn btn-primary"
          disabled={asking}
          onClick={() => void ask(false)}
        >
          {t('aiAskLocal')}
        </button>
        <button
          type="button"
          className="btn"
          disabled={asking || !props.cloudConsent}
          onClick={() => void ask(true)}
        >
          {t('aiAskCloud')}
        </button>
      </div>
      <label className="consent-row">
        <input
          type="checkbox"
          checked={props.cloudConsent}
          onChange={(event) => props.onCloudConsent(event.target.checked)}
        />
        {t('aiCloudConsent')}
      </label>
      <p className="sheet-note">{t('aiCloudWarning')}</p>
      {askFailed ? (
        <p className="sheet-error" role="alert">
          {t('aiUnavailable')}
        </p>
      ) : null}
      {answer ? (
        <div className="ai-answer">
          <h3>{t('aiAnswer')}</h3>
          <p dir="auto">{answer}</p>
        </div>
      ) : null}
    </section>
  );
}
