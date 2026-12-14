/**
 * Contextual AI evidence builder (Task J): focus entity + direct
 * neighbors + relationships + related events + attribution/limitations.
 * Observations and inferences are separated; nothing is invented.
 * Pure/tested. Reuses the existing ai_ask/ai_status service kinds.
 */
import {
  MAX_PROMPT_EVENTS,
  MAX_PROMPT_NEIGHBORS,
  MAX_PROMPT_RELATIONSHIPS,
  type Language,
} from './constants';
import { edgeStyle, entityDisplayLabel, nodeLines, relationshipLabel } from './graph';
import { translate } from './i18n';
import { eventsForEntity } from './timeline';
import type { EventEnvelope, GraphNeighborhood, GraphRelationship } from './types';

export type AiAction = 'explain_node' | 'explain_relationship' | 'analyze_behavior';

export interface AiContext {
  observations: string[];
  inferences: string[];
  limitations: string[];
  prompt: string;
}

function entityLine(
  graph: GraphNeighborhood,
  entityId: string,
  lang: Language,
): string {
  const entity =
    graph.center.id === entityId
      ? graph.center
      : graph.entities.find((candidate) => candidate.id === entityId);
  if (!entity) return `- id=${entityId}`;
  const details = nodeLines(entity, lang)
    .map((line) => `${line.label}=${line.value}`)
    .join('; ');
  return `- ${entityDisplayLabel(entity, lang)} [kind=${entity.kind} id=${entity.id}] ${details}`;
}

export function buildAiContext(
  lang: Language,
  graph: GraphNeighborhood,
  selectedRelationship: GraphRelationship | null,
  events: EventEnvelope[],
  action: AiAction,
): AiContext {
  const t = (key: Parameters<typeof translate>[1]) => translate(lang, key);
  const observations: string[] = [];
  const inferences: string[] = [];
  const limitations: string[] = [];

  observations.push(entityLine(graph, graph.center.id, lang));
  for (const entity of graph.entities.slice(0, MAX_PROMPT_NEIGHBORS)) {
    observations.push(entityLine(graph, entity.id, lang));
  }

  for (const rel of graph.relationships.slice(0, MAX_PROMPT_RELATIONSHIPS)) {
    const label = relationshipLabel(rel, graph.center.id, lang);
    const line =
      `- ${rel.from} -[${rel.kind}: ${label}]-> ${rel.to}` +
      ` attribution_method=${rel.attribution_method ?? 'unknown'}` +
      ` confidence=${rel.confidence ?? 'unknown'}` +
      (rel.source_event_id ? ` source_event=${rel.source_event_id}` : '');
    if (edgeStyle(rel) === 'observed') observations.push(line);
    else inferences.push(line);
  }

  const related = eventsForEntity(events, graph.center.id).slice(-MAX_PROMPT_EVENTS);
  for (const event of related) {
    observations.push(
      `- [${event.event_id}] ${new Date(event.occurred_at_ms).toISOString()} ${event.event_type} ${JSON.stringify(event.payload)}`,
    );
  }

  if (graph.truncated) {
    limitations.push(
      `Neighborhood truncated: ${graph.counts.omitted_neighbors ?? 0} neighbors omitted of ${graph.counts.total_neighbors ?? 0}.`,
    );
  }
  if (graph.at_ms != null) {
    limitations.push(
      `Historical reconstruction at ${new Date(graph.at_ms).toISOString()}; current-snapshot data (services, resources) is not presented for past instants.`,
    );
  }
  const unknownAttribution = graph.entities.filter(
    (entity) => entity.attribution === 'unknown',
  ).length;
  if (unknownAttribution > 0) {
    limitations.push(`${unknownAttribution} neighbor(s) have unknown attribution.`);
  }
  if (related.length === 0) {
    limitations.push('No events in the loaded timeline are attributed to the focused entity.');
  }

  const question =
    action === 'explain_relationship'
      ? t('promptQuestionExplainRelationship')
      : action === 'analyze_behavior'
        ? t('promptQuestionAnalyze')
        : t('promptQuestionExplainNode');

  const lines: string[] = [t('promptIntro'), '', `## ${t('promptFocus')}`];
  lines.push(entityLine(graph, graph.center.id, lang));
  lines.push('', `## ${t('promptNeighbors')}`);
  lines.push(
    ...(graph.entities.length
      ? graph.entities
          .slice(0, MAX_PROMPT_NEIGHBORS)
          .map((entity) => entityLine(graph, entity.id, lang))
      : [t('none')]),
  );
  lines.push('', `## ${t('promptRelationships')}`);
  const relLines = graph.relationships
    .slice(0, MAX_PROMPT_RELATIONSHIPS)
    .map((rel) => {
      const selected = selectedRelationship?.id === rel.id ? ' [SELECTED]' : '';
      return `- ${rel.from} -[${rel.kind}]-> ${rel.to} style=${edgeStyle(rel)} attribution_method=${rel.attribution_method ?? 'unknown'} confidence=${rel.confidence ?? 'unknown'}${selected}`;
    });
  lines.push(...(relLines.length ? relLines : [t('none')]));
  lines.push('', `## ${t('promptEvents')}`);
  lines.push(
    ...(related.length
      ? related.map(
          (event) =>
            `- [${event.event_id}] ${new Date(event.occurred_at_ms).toISOString()} ${event.event_type} ${JSON.stringify(event.payload)}`,
        )
      : [t('none')]),
  );
  lines.push('', `## ${t('aiObservations')}`, ...observations);
  lines.push('', `## ${t('aiInferences')}`, ...(inferences.length ? inferences : [t('none')]));
  lines.push('', `## ${t('aiLimitations')}`, ...(limitations.length ? limitations : [t('none')]));
  lines.push('', question);

  return { observations, inferences, limitations, prompt: lines.join('\n') };
}
