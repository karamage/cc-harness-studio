import { HighlightStyle, syntaxHighlighting } from '@codemirror/language';
import { EditorView } from '@codemirror/view';
import { tags as t } from '@lezer/highlight';

const chrome = EditorView.theme(
  {
    '&': { color: '#d5dbe7', backgroundColor: 'transparent', height: '100%' },
    '&.cm-focused': { outline: 'none' },
    '.cm-content': { caretColor: '#a5b4fc', padding: '10px 0 40vh' },
    '.cm-line': { padding: '0 18px 0 8px' },
    '.cm-cursor': { borderLeftColor: '#a5b4fc', borderLeftWidth: '2px' },
    '&.cm-focused > .cm-scroller > .cm-selectionLayer .cm-selectionBackground, .cm-selectionBackground': {
      backgroundColor: '#33407a99',
    },
    '.cm-activeLine': { backgroundColor: '#ffffff08' },
    '.cm-activeLineGutter': { backgroundColor: 'transparent', color: '#cbd5e1' },
    '.cm-selectionMatch': { backgroundColor: '#6366f130' },
    '.cm-matchingBracket, &.cm-focused .cm-matchingBracket': { backgroundColor: '#6366f145', outline: 'none' },
    '.cm-foldGutter .cm-gutterElement': { color: '#64748b', cursor: 'pointer' },
    '.cm-foldPlaceholder': { background: '#1b2436', border: 'none', color: '#94a3b8', padding: '0 6px' },
    // 参照リンク
    '.cm-ref': { textDecoration: 'underline', textDecorationColor: '#64748b', textUnderlineOffset: '3px' },
    '&.cm-mod-down .cm-ref': { cursor: 'pointer', color: '#a5b4fc', textDecorationColor: '#a5b4fc' },
    // ツールチップ・補完
    '.cm-tooltip': {
      background: '#121927',
      border: '1px solid #2a3650',
      borderRadius: '8px',
      boxShadow: '0 12px 32px rgba(0,0,0,.5)',
      overflow: 'hidden',
    },
    '.cm-tooltip.cm-tooltip-autocomplete > ul': { fontFamily: 'inherit', maxHeight: '18em', padding: '4px' },
    '.cm-tooltip.cm-tooltip-autocomplete > ul > li': { padding: '4px 8px', borderRadius: '5px' },
    '.cm-tooltip-autocomplete ul li[aria-selected]': { background: '#3730a3', color: '#fff' },
    '.cm-completionDetail': { color: '#94a3b8', fontStyle: 'normal', marginLeft: '12px', fontSize: '11px' },
    '.cm-completionMatchedText': { textDecoration: 'none', color: '#a5b4fc', fontWeight: '600' },
    '.cm-completionIcon': { display: 'none' },
    // 診断
    '.cm-diagnostic': { padding: '8px 12px', borderLeft: 'none', maxWidth: '460px', fontFamily: 'system-ui, sans-serif' },
    '.cm-diagnostic-error': { boxShadow: 'inset 3px 0 #fb7185' },
    '.cm-diagnostic-warning': { boxShadow: 'inset 3px 0 #fbbf24' },
    '.cm-diagnostic-info': { boxShadow: 'inset 3px 0 #38bdf8' },
    '.cm-diagnosticAction': {
      background: '#4f46e5',
      borderRadius: '5px',
      padding: '3px 9px',
      margin: '6px 6px 0 0',
      fontSize: '11.5px',
      cursor: 'pointer',
    },
    '.cm-lintRange-error': { backgroundImage: 'none', borderBottom: '2px dotted #fb7185' },
    '.cm-lintRange-warning': { backgroundImage: 'none', borderBottom: '2px dotted #fbbf24' },
    '.cm-lintRange-info': { backgroundImage: 'none', borderBottom: '2px dotted #38bdf8' },
    '.cm-gutter-lint': { width: '14px' },
    '.cm-lint-marker': { width: '8px', height: '8px', borderRadius: '50%', content: 'none', margin: '6px 3px' },
    '.cm-lint-marker-error': { background: '#fb7185' },
    '.cm-lint-marker-warning': { background: '#fbbf24' },
    '.cm-lint-marker-info': { background: '#38bdf8' },
    // 検索
    '.cm-panels': { background: '#0f1522', color: '#d5dbe7', borderColor: '#1f2a40' },
    '.cm-panels-top': { borderBottom: '1px solid #1f2a40' },
    '.cm-panel.cm-search': { padding: '8px 34px 8px 12px', fontSize: '12px' },
    '.cm-panel.cm-search label': { fontSize: '11.5px', color: '#a8b3c7' },
    '.cm-textfield': { background: '#0a0e17', border: '1px solid #2a3650', borderRadius: '5px', color: '#e6eaf2', padding: '3px 8px' },
    '.cm-button': { background: '#1b2436', border: '1px solid #2a3650', borderRadius: '5px', color: '#d5dbe7', padding: '3px 9px' },
    '.cm-searchMatch': { backgroundColor: '#f59e0b40', outline: '1px solid #f59e0b80' },
    '.cm-searchMatch-selected': { backgroundColor: '#f59e0b80' },
    // 差分
    '&.cm-merge-b .cm-changedLine': { backgroundColor: '#10b98118' },
    '&.cm-merge-b .cm-changedText': { background: '#10b98140' },
    '.cm-deletedChunk': { position: 'relative', backgroundColor: '#f43f5e14', paddingLeft: '8px' },
    '.cm-deletedChunk .cm-deletedText, .cm-deletedLine del': { background: '#f43f5e3a', textDecoration: 'none' },
    '.cm-deletedChunk .cm-chunkButtons': { insetInlineEnd: '12px', top: '2px', display: 'flex', gap: '4px', zIndex: '5' },
    '.cm-changeGutter': { width: '3px', paddingLeft: '0' },
    '.cm-collapsedLines': { background: '#141b2a', color: '#94a3b8', padding: '4px 14px' },
  },
  { dark: true },
);

const colors = HighlightStyle.define([
  { tag: t.heading, color: '#f1f5f9', fontWeight: '700' },
  { tag: [t.keyword, t.operatorKeyword, t.modifier], color: '#c4b5fd' },
  { tag: [t.string, t.special(t.string)], color: '#a7e3b5' },
  { tag: [t.monospace], color: '#fcd9a0' },
  { tag: [t.link, t.url], color: '#8fb8ff' },
  { tag: [t.propertyName, t.attributeName, t.definition(t.propertyName)], color: '#93c5fd' },
  { tag: [t.number, t.bool, t.null, t.atom], color: '#fdba8c' },
  { tag: [t.comment, t.quote], color: '#8492a9', fontStyle: 'italic' },
  { tag: [t.variableName, t.name], color: '#d5dbe7' },
  { tag: [t.function(t.variableName), t.standard(t.name)], color: '#7dd3fc' },
  { tag: [t.processingInstruction, t.punctuation, t.contentSeparator, t.meta], color: '#7f8ba3' },
  { tag: t.strong, fontWeight: '700', color: '#f1f5f9' },
  { tag: t.emphasis, fontStyle: 'italic' },
  { tag: t.strikethrough, textDecoration: 'line-through' },
]);

export const studioTheme = [chrome, syntaxHighlighting(colors)];
