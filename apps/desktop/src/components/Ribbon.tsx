/**
 * Ribbon navigation (mockup 02): section tabs, each with grouped tools.
 * Tool definitions are data; labels come from i18n keys only.
 */
import type { MessageKey } from '../i18n';

export type Section =
  | 'home'
  | 'processes'
  | 'network'
  | 'files'
  | 'services'
  | 'resources'
  | 'timeline'
  | 'investigation'
  | 'ai'
  | 'control';

export const SECTIONS: { id: Section; label: MessageKey }[] = [
  { id: 'home', label: 'navHome' },
  { id: 'processes', label: 'navProcesses' },
  { id: 'network', label: 'navNetwork' },
  { id: 'files', label: 'navFiles' },
  { id: 'services', label: 'navServices' },
  { id: 'resources', label: 'navResources' },
  { id: 'timeline', label: 'navTimeline' },
  { id: 'investigation', label: 'navInvestigation' },
  { id: 'ai', label: 'navAi' },
  { id: 'control', label: 'navControl' },
];

export interface RibbonTool {
  id: string;
  label: MessageKey;
  icon: string;
}
export interface RibbonGroup {
  label: MessageKey;
  tools: RibbonTool[];
}

const tool = (id: string, label: MessageKey, icon: string): RibbonTool => ({ id, label, icon });

const COMMON_INTELLIGENCE: RibbonGroup = {
  label: 'groupIntelligence',
  tools: [
    tool('investigate', 'toolInvestigate', '◎'),
    tool('analyze', 'toolAnalyze', '⬡'),
    tool('generate-prompt', 'toolGeneratePrompt', '✦'),
    tool('ask-ai', 'toolAskAi', '✧'),
  ],
};
const COMMON_ACTIONS: RibbonGroup = {
  label: 'groupActions',
  tools: [
    tool('capture', 'toolCapture', '▣'),
    tool('export', 'toolExport', '⇪'),
    tool('report', 'toolReport', '▤'),
  ],
};

export const RIBBON: Record<Section, RibbonGroup[]> = {
  home: [
    {
      label: 'groupView',
      tools: [
        tool('overview', 'toolOverview', '▦'),
        tool('topology', 'toolTopology', '⑂'),
        tool('process-tree', 'toolProcessTree', '⑃'),
      ],
    },
    {
      label: 'groupNavigation',
      tools: [
        tool('expand', 'toolExpand', '⤢'),
        tool('collapse', 'toolCollapse', '⤡'),
        tool('zoom-in', 'toolZoomIn', '⊕'),
        tool('zoom-out', 'toolZoomOut', '⊖'),
        tool('fit', 'toolFit', '⛶'),
      ],
    },
    {
      label: 'groupTime',
      tools: [
        tool('live-view', 'toolLiveView', '▶'),
        tool('history', 'toolHistory', '◷'),
        tool('playback', 'toolPlayback', '⏵'),
      ],
    },
    {
      label: 'groupAnalysis',
      tools: [
        tool('filters', 'toolFilters', '⧩'),
        tool('search', 'toolSearch', '⌕'),
        tool('highlight', 'toolHighlight', '✎'),
        tool('group', 'toolGroup', '⬢'),
        tool('layout', 'toolLayout', '▩'),
      ],
    },
    COMMON_INTELLIGENCE,
    COMMON_ACTIONS,
  ],
  processes: [
    {
      label: 'groupView',
      tools: [tool('topology', 'toolTopology', '⑂'), tool('refresh', 'toolRefresh', '↻')],
    },
    {
      label: 'groupProcess',
      tools: [
        tool('terminate', 'toolTerminate', '⏻'),
        tool('block-network', 'toolBlockNetwork', '⊘'),
        tool('investigate', 'toolInvestigate', '◎'),
      ],
    },
    COMMON_ACTIONS,
  ],
  network: [
    {
      label: 'groupView',
      tools: [tool('refresh', 'toolRefresh', '↻'), tool('filters', 'toolFilters', '⧩')],
    },
    {
      label: 'groupProcess',
      tools: [tool('block-network', 'toolBlockNetwork', '⊘')],
    },
    COMMON_INTELLIGENCE,
    COMMON_ACTIONS,
  ],
  files: [
    {
      label: 'groupView',
      tools: [tool('refresh', 'toolRefresh', '↻'), tool('search', 'toolSearch', '⌕')],
    },
    COMMON_INTELLIGENCE,
    COMMON_ACTIONS,
  ],
  services: [
    {
      label: 'groupView',
      tools: [tool('refresh', 'toolRefresh', '↻'), tool('search', 'toolSearch', '⌕')],
    },
    COMMON_ACTIONS,
  ],
  resources: [
    {
      label: 'groupView',
      tools: [tool('refresh', 'toolRefresh', '↻'), tool('history', 'toolHistory', '◷')],
    },
    COMMON_INTELLIGENCE,
    COMMON_ACTIONS,
  ],
  timeline: [
    {
      label: 'groupTime',
      tools: [
        tool('live-view', 'toolLiveView', '▶'),
        tool('history', 'toolHistory', '◷'),
        tool('playback', 'toolPlayback', '⏵'),
      ],
    },
    {
      label: 'groupAnalysis',
      tools: [tool('filters', 'toolFilters', '⧩'), tool('search', 'toolSearch', '⌕')],
    },
    COMMON_ACTIONS,
  ],
  investigation: [
    {
      label: 'groupEvidence',
      tools: [
        tool('create-investigation', 'toolCreateInvestigation', '◎'),
        tool('analyze', 'toolAnalyze', '⬡'),
        tool('generate-prompt', 'toolGeneratePrompt', '✦'),
      ],
    },
    COMMON_ACTIONS,
  ],
  ai: [COMMON_INTELLIGENCE, COMMON_ACTIONS],
  control: [
    {
      label: 'groupPolicy',
      tools: [
        tool('create-policy', 'toolCreatePolicy', '＋'),
        tool('refresh', 'toolRefresh', '↻'),
      ],
    },
    {
      label: 'groupProcess',
      tools: [
        tool('terminate', 'toolTerminate', '⏻'),
        tool('block-network', 'toolBlockNetwork', '⊘'),
      ],
    },
    COMMON_ACTIONS,
  ],
};

interface RibbonProps {
  section: Section;
  onSection: (section: Section) => void;
  onTool: (toolId: string) => void;
  t: (key: MessageKey) => string;
}

export function Ribbon({ section, onSection, onTool, t }: RibbonProps) {
  return (
    <div className="ribbon">
      <nav className="ribbon-tabs" aria-label={t('navHome')}>
        {SECTIONS.map((s) => (
          <button
            key={s.id}
            type="button"
            className={s.id === section ? 'ribbon-tab active' : 'ribbon-tab'}
            onClick={() => onSection(s.id)}
          >
            {t(s.label)}
          </button>
        ))}
      </nav>
      <div className="ribbon-tools">
        {RIBBON[section].map((group) => (
          <div className="ribbon-group" key={group.label}>
            <div className="ribbon-group-tools">
              {group.tools.map((item) => (
                <button
                  key={item.id}
                  type="button"
                  className="ribbon-tool"
                  onClick={() => onTool(item.id)}
                >
                  <span className="ribbon-tool-icon" aria-hidden="true">{item.icon}</span>
                  <span>{t(item.label)}</span>
                </button>
              ))}
            </div>
            <div className="ribbon-group-label">{t(group.label)}</div>
          </div>
        ))}
      </div>
    </div>
  );
}
