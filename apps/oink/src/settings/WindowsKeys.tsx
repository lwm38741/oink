import { Button, Row, Select, Switch } from 'oink-ui';
import { tr } from '../i18n';
import { WINDOWS_DEFAULTS, type PrefsApi } from './prefs';

const modifiers = ['command', 'option', 'control'];
const editing = ['backspace', 'delete'];
const destinations = ['ctrl', 'win', 'alt', 'shift', 'caps', 'none'];
const fnDestinations = ['ctrl', 'win', 'alt', 'shift', 'rightCtrl', 'rightWin', 'rightAlt', 'rightShift', 'none'];
const labels: Record<string, string> = {
    command: 'Command (⌘)', option: 'Option (⌥)', control: 'Control (⌃)',
    ctrl: 'Ctrl', win: 'Win', alt: 'Alt', backspace: 'Backspace', delete: 'Delete',
    shift: 'Shift', caps: 'Caps Lock', fn: 'Fn',
    get none() { return tr('mapping|无'); },
    get rightCtrl() { return tr('右 Ctrl'); }, get rightWin() { return tr('右 Win'); },
    get rightAlt() { return tr('右 Alt'); }, get rightShift() { return tr('右 Shift'); },
};

export function assignWindowsKey(keys: Record<string, string>, source: string, value: string) {
    const group = modifiers.includes(source) ? modifiers : editing.includes(source) ? editing : [];
    // The three main modifiers and the two deletion keys swap occupied targets.
    // Advanced destinations (including None) may intentionally be shared.
    const other = (editing.includes(source) || ['ctrl','win','alt'].includes(value))
        ? group.find(key => key !== source && keys[key] === value) : undefined;
    return { ...keys, ...(other ? { [other]: keys[source] } : {}), [source]: value };
}

export function WindowsKeys({ api }: { api: PrefsApi }) {
    const { prefs, setPrefs } = api;
    const map = prefs.keyCustom.mac;
    const keys: Record<string,string> = { ...WINDOWS_DEFAULTS, ...map.keys };
    const save = (key?: string, value?: string) => setPrefs(p => {
        const map = p.keyCustom.mac;
        const current: Record<string,string> = { ...WINDOWS_DEFAULTS, ...map.keys };
        const next = key && value ? assignWindowsKey(current, key, value) : { ...map.keys, ...WINDOWS_DEFAULTS };
        // Older clients could write asymmetric tables. Synchronize only a changed pair.
        const right = { ...map.right };
        for (const src of Object.keys(right)) {
            if (next[src] !== current[src] || (!key && modifiers.includes(src))) delete right[src];
        }
        return { ...p, keyPreset: 'custom', keyCustomTouched: { ...p.keyCustomTouched, mac: true },
            keyCustom: { ...p.keyCustom, mac: { ...map, keys: next, right } } };
    });
    const split = tr('Caps Lock 短按 / 长按分开映射');
    const allowFn = tr('允许映射 Fn 键');
    function row(key: string, title: string, choices = destinations) {
        const hold = key === 'capsLong';
        const selected = hold ? map.capsLong ?? keys.caps : keys[key] ?? 'ctrl';
        const options = [...new Set([...choices, selected])].map(value => ({ value, label: labels[value] ?? value }));
        return <Row key={key} label={title} description={map.right?.[key] !== undefined ? tr('保留了单独的右键映射，修改后左右同步。') : undefined}>
            <Select size="sm" aria-label={title} options={options} value={selected} onChange={v => {
                if (!hold) save(key,v);
                else setPrefs(p => ({ ...p, keyCustom:{ ...p.keyCustom, mac:{ ...p.keyCustom.mac, capsLong:v } } }));
            }}/>
        </Row>;
    }
    return <div className="windows-keys">
        {modifiers.map(key => row(key, labels[key]))}
        {row('backspace','Delete (⌫)',editing)}
        {row('delete','Fn + Delete (⌦)',editing)}
        <Row label={tr('左右修饰键同步映射')} description={tr('选择已占用的 Ctrl、Win、Alt 或删除键时，两项会自动交换。')}>
            <Button size="sm" onClick={() => save()}>{tr('还原默认')}</Button>
        </Row>
        {row('shift','Shift (⇧)')}
        {row('caps', 'Caps Lock (⇪)' + (prefs.capsSplit ? tr('（短按）') : ''))}
        {prefs.capsSplit && row('capsLong','Caps Lock (⇪)' + tr('（长按）'))}
        <Row label={split}>
            <Switch aria-label={split} checked={prefs.capsSplit} onChange={on => setPrefs(p => {
                const current = p.keyCustom.mac;
                const mac = on && !current.capsLong ? { ...current, capsLong: current.keys.caps ?? 'caps' } : current;
                return { ...p, capsSplit: on, keyCustom: { ...p.keyCustom, mac } };
            })}/>
        </Row>
        <Row label={allowFn} description={tr('Fn / 地球键的系统功能可能仍会在本机触发，映射的修饰键会同时发送到远端')}>
            <Switch aria-label={allowFn} checked={prefs.allowFnMapping} onChange={on => api.set('allowFnMapping',on)}/>
        </Row>
        {prefs.allowFnMapping && row('fn','Fn',fnDestinations)}
    </div>;
}
