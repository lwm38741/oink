import { Row, Segmented, Select } from 'oink-ui';
import { tr } from '../i18n';
import type { Platform } from '../window/DesktopWindow';
import { presetMap, type KeyPreset, type PrefsApi } from './prefs';
import { WindowsKeys } from './WindowsKeys';

const sources: Record<string,string> = { ctrl:'Ctrl', win:'Win', alt:'Alt', shift:'Shift', caps:'Caps Lock' };

export function KeyMapControl({ platform, api, label }: { platform: Platform; api: PrefsApi; label: string }) {
    if (platform === 'mac') return <WindowsKeys api={api}/>;
    const { prefs, setPrefs } = api;
    const preset = prefs.keyPreset;
    const map = preset === 'custom' ? prefs.keyCustom.win : presetMap('win', preset);
    const targets: Record<string,string> = {
        control:'Control (⌃)', option:'Option (⌥)', command:'Command (⌘)', shift:'Shift (⇧)', caps:'Caps Lock (⇪)', none:tr('mapping|无'),
    };
    const choosePreset = (keyPreset: KeyPreset) => setPrefs(p => {
        if (keyPreset === 'custom' && !p.keyCustomTouched.win && p.keyPreset !== 'custom') {
            return { ...p, keyPreset, keyCustom: { ...p.keyCustom, win: presetMap('win',p.keyPreset) },
                keyCustomTouched: { ...p.keyCustomTouched, win:true } };
        }
        return { ...p, keyPreset, keyCustomTouched: { ...p.keyCustomTouched, win: p.keyCustomTouched.win || p.keyPreset === 'custom' } };
    });
    return <div className="windows-keys">
        <Segmented<KeyPreset> size="sm" aria-label={tr('{0}：预设',label)} value={preset} onChange={choosePreset}
            options={[{ value:'mac',label:tr('Mac 手感') },{ value:'win',label:tr('Windows 手感') },{ value:'custom',label:tr('自定义') }]}/>
        {Object.entries(sources).map(([key,title]) => {
            const v = map.keys[key];
            const options = [...new Set([...Object.keys(targets),v])].map(value => ({ value, label:targets[value] ?? value }));
            return <Row key={key} label={title}>
                <Select size="sm" disabled={preset!=='custom'} aria-label={title} value={v} options={options} onChange={value => setPrefs(p => ({
                    ...p, keyCustom: { ...p.keyCustom, win:{ keys: { ...p.keyCustom.win.keys, [key]:value } } },
                    keyCustomTouched: { ...p.keyCustomTouched, win:true },
                }))}/>
            </Row>;
        })}
    </div>;
}
