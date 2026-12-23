import { it, expect } from 'vitest';
import { sectionsFor } from './schema';
it('retains only the requested Mac sections and controls', () => {
  const sections = sectionsFor('mac');
  expect(sections.map(s => s.id)).toEqual(['general','input','audio','shortcuts','permissions','diagnostics']);
  const ids = (section: string) => sections.find(s=>s.id===section)!.items.map(i=>i.id);
  expect(ids('general')).toEqual(['launchAtLogin','showInMenuBar']);
  expect(ids('input')).toEqual(expect.arrayContaining(['keymap','pointerGain','pollLimit']));
  expect(ids('shortcuts')).toEqual(['sc-keyboardRelease','sc-lockEscape']);
  expect(ids('diagnostics')).toEqual(['logLevel','logMaxMb']);
});
