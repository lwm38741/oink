import { tr } from '../i18n';
import { useEffect, useId, useRef, useState } from 'react';
import type { ReactNode } from 'react';
import { Accordion, Button, Group, Icon, Input, Row, Select, Switch, toast } from 'oink-ui';
import type { Platform } from '../window/DesktopWindow';
import { api as backend } from '../api/client';
import { agent, useAgent } from '../api/store';
import { MicrophoneInput } from './MicrophoneInput';
import { VirtualMicrophoneDescription, VirtualMicrophone, MicrophonePermission } from './VirtualMicrophone';
import { GainControl } from './GainControl';
import { KeyMapControl } from './KeyMap';
import { PermissionRow } from '../permissions/PermissionRow';
import { PermissionControl } from '../permissions/PermissionControl';
import { useGrant } from './useGrant';
import { SHORTCUTS, deviceShortcuts, ShortcutRecorder, spokenKeys } from './Shortcuts';
import type { ShortcutId } from './Shortcuts';
import type { LogLevel, PermissionId, Prefs, PrefsApi } from './prefs';
import { searchSections, sectionsFor, text } from './schema';
import type { ItemMeta, SectionId } from './schema';
export type PermState = 'granted' | 'denied' | 'not_granted' | 'not_determined' | 'unknown' | 'unsupported' | 'not_required' | 'restart_required';
export interface SettingsJump {
    section: SectionId;
    item?: string;
    n: number;
}
function hl(s: string, q: string): ReactNode {
    const k = q.trim();
    if (!k)
        return s;
    const i = s.toLowerCase().indexOf(k.toLowerCase());
    if (i < 0)
        return s;
    return <>{s.slice(0, i)}<mark className="setp__hit">{s.slice(i, i + k.length)}</mark>{s.slice(i + k.length)}</>;
}
export function SettingsPage({ open, platform, api, query, jump, onActive, perms, onGrant, onOpenPermissionSettings, onLog }: {
    open: boolean;
    platform: Platform;
    api: PrefsApi;
    query: string;
    jump: SettingsJump | null;
    onActive: (id: SectionId) => void;
    perms: Record<PermissionId, PermState>;
    onGrant: (id: PermissionId) => void | Promise<void>;
    onOpenPermissionSettings?: (id: PermissionId) => void | Promise<void>;
    onLog: (text: string, tone?: 'neutral' | 'info' | 'success' | 'warning' | 'danger') => void;
}) {
    const { prefs, set } = api;
    const [logDraft,setLogDraft] = useState(prefs.logMaxMb);
    useEffect(()=>setLogDraft(prefs.logMaxMb),[prefs.logMaxMb]);
    const agentState = useAgent();
    const scroller = useRef<HTMLDivElement | null>(null);
    const uid = useId();
    const applicable = (item: ItemMeta) => (item.id !== 'perm-network' || perms.network !== 'not_required')
    const contactsAvailable = agentState.input?.contacts_injection_available === true;
    const shortcuts = [...SHORTCUTS.filter(s => !s.only || s.only === platform), ...deviceShortcuts(agentState.input?.hotkeys ?? [], agentState.cards?.cards ?? [])];
    const sections = sectionsFor(platform, shortcuts).map(s => ({ ...s, items: s.items.filter(applicable) }));
    const found = searchSections(platform, query, shortcuts);
    const shown = sections.filter((s) => {
        const keep = found.get(s.id);
        return keep === 'all' || (keep && s.items.some(i => keep.has(i.id)));
    });
    const lockUntil = useRef(0);
    const spy = () => {
        const el = scroller.current;
        if (!el || performance.now() < lockUntil.current)
            return;
        const secs = Array.from(el.querySelectorAll<HTMLElement>('[data-section]'));
        if (!secs.length)
            return;
        const top = el.getBoundingClientRect().top;
        const atEnd = el.scrollTop + el.clientHeight >= el.scrollHeight - 2;
        let cur = secs[0];
        for (const s of secs)
            if (s.getBoundingClientRect().top - top <= 32)
                cur = s;
        if (atEnd && el.scrollTop > 0)
            cur = secs[secs.length - 1];
        onActive(cur.dataset.section as SectionId);
    };
    useEffect(() => { scroller.current?.scrollTo({ top: 0 }); spy(); }, [query]);
    const [flash, setFlash] = useState<{
        id: string;
        n: number;
    } | null>(null);
    useEffect(() => {
        if (!jump || !scroller.current)
            return;
        const el = scroller.current;
        const target = el.querySelector<HTMLElement>(jump.item ? `[data-item="${jump.item}"]` : `[data-section="${jump.section}"]`);
        if (!target)
            return;
        const smooth = false;
        // Measure from the rows' own box: it carries the entry rise, so a
        // jump that opens the page lands where the row settles.
        const inner = target.closest<HTMLElement>('.setp__inner')!;
        const y = target.getBoundingClientRect().top - inner.getBoundingClientRect().top + inner.offsetTop - (jump.item ? 48 : 0);
        lockUntil.current = performance.now() + (smooth ? 900 : 0);
        el.scrollTo({ top: Math.max(0, y), behavior: smooth ? 'smooth' : 'auto' });
        onActive(jump.section);
        if (jump.item)
            setFlash({ id: jump.item, n: jump.n });
    }, [jump?.n]);
    const grant = useGrant(onGrant, onOpenPermissionSettings);
    const [scError, setScError] = useState<{
        id: ShortcutId;
        text: string;
    } | null>(null);
    useEffect(() => {
        if (!scError)
            return;
        const t = window.setTimeout(() => setScError(null), 3000);
        return () => window.clearTimeout(t);
    }, [scError]);
    const toggle = (k: keyof Prefs, label: string) => (v: boolean) => { set(k, v as never); onLog(`${label}：${v ? tr('开') : tr('关')}`); };
    const control = (item: ItemMeta, label: string): {
        node: ReactNode;
        stack?: boolean;
        desc?: ReactNode;
        /** Show the control inside a collapsed disclosure under the label. */
        panel?: boolean;
        className?: string;
    } => {
        const sw = (k: keyof Prefs) => ({ node: <Switch aria-label={label} checked={prefs[k] as boolean} onChange={toggle(k, label)}/> });
        switch (item.id) {
            case 'launchAtLogin': {
                // Windows: launch at login also runs KVM Lite at the sign-in screen with this
                // user's device identity; that machine-level part may still need approval.
                const machine = api.launchStatus?.state === 'enabled' ? api.launchStatus.prelogin?.state : undefined;
                const machineDesc = machine === 'off' ? tr('登录前可用需要管理员授权') : machine === 'other_user' ? tr('登录前可用正在使用另一位用户的身份') : undefined;
                return { desc: api.launchStatus?.state === 'requires_approval' ? tr('需要在系统设置中批准登录项') : machineDesc, node:<span className="setp__btns">{api.launchStatus?.state === 'requires_approval' && <Button size="sm" onClick={()=>{void backend.openLaunchAtLoginSettings().catch(()=>agent.fail('unavailable'));}}>{tr('打开设置')}</Button>}{machineDesc && <Button size="sm" onClick={()=>{void api.confirmLaunchAtLogin(true).catch(()=>toast.danger({ title: tr('无法更改「{0}」', label), description: tr('不可用') }));}}>{tr('授权')}</Button>}<Switch aria-label={label} checked={prefs.launchAtLogin} onChange={toggle('launchAtLogin',label)} disabled={api.launchStatus?.state === 'unavailable'}/></span> };
            }
            case 'showInMenuBar':
            case 'scrollInvert':
            case 'forwardWheelByLines':
            case 'forwardInjectedInput':
            case 'takeForegroundOnLeave':
            case 'quickerCompat':
            case 'keepLocalPlayback':
                return sw(item.id);
            case 'touchpadInject': return {
                desc: !contactsAvailable ? <>{text(item.desc, platform)} · {tr('原生触摸板注入暂不可用')}</> : undefined,
                node: <Switch aria-label={label} checked={prefs.touchpadInject} onChange={toggle('touchpadInject',label)} disabled={!contactsAvailable}/>,
            };
            case 'nativeMultifinger': return { node: <Switch aria-label={label} checked={prefs.nativeMultifinger} onChange={toggle('nativeMultifinger',label)} disabled={!contactsAvailable || !prefs.touchpadInject}/> };
            case 'macScrollFeel': return { node: <Switch aria-label={label} checked={prefs.macScrollFeel} onChange={toggle('macScrollFeel',label)} disabled={!contactsAvailable || !prefs.touchpadInject}/> };
            case 'keymap':
                return { desc: api.hasOverrides ? tr('有按设备设置的覆盖') : undefined, node: <KeyMapControl platform={platform} api={api} label={label}/>, stack: true };
            case 'pollLimit':
                return {
                    node: (<Select size="sm" aria-label={label} value={prefs.pollLimit} onChange={(v) => { set('pollLimit', v as Prefs['pollLimit']); onLog(tr('指针事件频率上限 → {0}', v === 'none' ? tr('不限制') : `${v} Hz`)); }} options={[
                            { value: '125', label: '125 Hz' },
                            { value: '250', label: '250 Hz' },
                            { value: '500', label: '500 Hz' },
                            { value: 'none', get label() {
                                    return tr('不限制');
                                } },
                        ]}/>),
                };
            case 'pointerGain':
                return { node: <GainControl label={label} value={prefs.pointerGain} onChange={(v) => set('pointerGain', v)} onCommit={(v) => onLog(tr('被控时指针速度增益 → {0}x', v.toFixed(2)))}/> };
            case 'virtualMicrophone': return {desc:<VirtualMicrophoneDescription windows={platform==='win'}/>,node:<VirtualMicrophone windows={platform==='win'} active={open}/>};
            case 'microphoneInput': return {node:<MicrophoneInput/>};
            case 'microphonePermission': return {node:<MicrophonePermission/>};
            case 'audioEncodingQuality': return {node:<Select size="sm" aria-label={label} value={prefs.audioEncodingQuality} onChange={(v) => set('audioEncodingQuality', v as Prefs['audioEncodingQuality'])} options={[{value:'smooth',label:tr('流畅')},{value:'quality',label:tr('质量')},{value:'lossless',label:tr('无损')}]}/>};
            case 'audioDevice': {
                const list = agentState.audio?.devices.find(d => d.device.map(v => v.toString(16).padStart(2, '0')).join('') === agentState.overview?.this_device.id)?.outputs ?? [];
                return {
                    node: (<Select size="sm" aria-label={label} value={prefs.audioDevice} onChange={(v) => { set('audioDevice', v); onLog(tr('音频输出设备 → {0}', v === 'default' ? tr('默认输出设备') : v)); }} options={[
                            { value: 'default', get label() {
                                    return tr('默认输出设备');
                                }, meta: list.find(d => d.is_default)?.name },
                            { get label() {
                                    return tr('输出设备');
                                }, options: list.map((d) => ({ value: d.id, label: d.name })) },
                        ]}/>),
                };
            }
            case 'logLevel':
                return {
                    node: (<Select size="sm" aria-label={label} value={prefs.logLevel} onChange={(v) => { set('logLevel', v as LogLevel); onLog(tr('日志级别 → {0}', v)); }} options={[
                            { value: 'error', get label() {
                                    return tr('错误');
                                }, meta: 'error' },
                            { value: 'warn', get label() {
                                    return tr('警告');
                                }, meta: 'warn' },
                            { value: 'info', get label() {
                                    return tr('信息');
                                }, meta: 'info' },
                            { value: 'debug', get label() {
                                    return tr('调试');
                                }, meta: 'debug' },
                            { value: 'trace', get label() {
                                    return tr('跟踪');
                                }, meta: 'trace' },
                        ]}/>),
                };
            case 'logMaxMb':
                return { node: <Input size="sm" className="setp__mb" aria-label={label} inputMode="numeric" suffix="MB" value={logDraft} invalid={!/^\d+$/.test(logDraft) || Number(logDraft) < 1} onChange={v => setLogDraft(v.replace(/\D/g,''))} onBlur={()=>{ if(/^\d+$/.test(logDraft) && Number(logDraft) >= 1) set('logMaxMb',logDraft); }}/> };
        }
        if (item.id.startsWith('sc-')) {
            const id = item.id.slice(3) as ShortcutId;
            const readOnly = id === 'keyboardRelease';
            const sc = readOnly
                ? { on: true, keys: (agentState.input?.keyboard_release_keys ?? []).map(key => key === 'Ctrl' ? 'Control' : key).join('+') }
                : prefs.shortcuts[id] ?? {on:false, keys:''};
            const clash = !readOnly && sc.on && sc.keys ? shortcuts.find((o) => o.id !== id && prefs.shortcuts[o.id]?.on && prefs.shortcuts[o.id]?.keys === sc.keys) : undefined;
            const err = scError?.id === id ? scError.text : clash ? tr('和「{0}」的快捷键重复', clash.label) : null;
            const setSc = (patch: Partial<typeof sc>) => set('shortcuts', { ...prefs.shortcuts, [id]: { ...sc, ...patch } });
            return {
                desc: err
                    ? <span className="setp__sc-err"><Icon name="alert"/>{err}</span>
                    : hl(text(item.desc, platform), query),
                node: (<span className="setp__sc">
            <ShortcutRecorder singleKey={id === 'lockEscape'} platform={platform} label={label} value={sc.keys} disabled={readOnly || !sc.on} invalid={!!clash} onChange={(v) => { setScError(null); setSc({ keys: v }); onLog(tr('快捷键「{0}」→ {1}', label, spokenKeys(platform, v))); }} onReject={(reason) => setScError({ id, text: reason })}/>
            <Switch disabled={readOnly} aria-label={tr('启用「{0}」快捷键', label)} checked={sc.on} onChange={readOnly ? undefined : (v) => { setSc({ on: v }); onLog(tr('快捷键「{0}」：{1}', label, v ? tr('开') : tr('关'))); }}/>
          </span>),
            };
        }
        if (item.id.startsWith('perm-')) {
            const id = item.id.slice(5) as PermissionId;
            return { desc: id === 'network' ? tr('系统设置 › 隐私与安全性 › 本地网络') : id === 'input' && perms.accessibility === 'granted' && perms.input === 'granted' ? tr('辅助功能已包含输入监控，无需重复授权') : undefined,
                node: <PermissionControl id={id} state={perms[id]} grant={grant}/> };
        }
        return { node: null };
    };
    const empty = shown.length === 0;
    return (<div className="setp ok-scroll" data-open={open ? '' : undefined} ref={(el) => { scroller.current = el; if (el)
        el.inert = !open; }} onScroll={spy} aria-hidden={!open || undefined}>
      <div className="setp__inner">
        {shown.map((s) => {
            const keep = found.get(s.id)!;
            const items = s.items.filter((i) => keep === 'all' || keep.has(i.id));
            return (<section key={s.id} className="setp__sec" data-section={s.id} aria-labelledby={`${uid}-${s.id}`}>
              <h2 className="setp__title" id={`${uid}-${s.id}`}>{hl(s.title, query)}</h2>
              {s.id === 'permissions' && <p className="setp__lead">{tr('KVM Lite 需要这些系统权限。没有授权的，对应的共享功能不可用。')}</p>}
              <Group className="setp__card" aria-busy={api.pending}>
                {items.length === 0 && <p className="setp__none">{tr('暂无可调整的设置')}</p>}
                {items.map((i) => {
                    const label = text(i.label, platform);
                    const c = control(i, label);
                    const desc = c.desc ?? (i.desc ? hl(text(i.desc, platform), query) : undefined);
                    const node = api.canEdit(i.id) || ['touchpadInject','nativeMultifinger','macScrollFeel'].includes(i.id) ? c.node : <span className="setp__note">{tr('不可用')}</span>;
                    const marks = { id: i.id === 'virtualMicrophone' ? 'settings-virtual-microphone' : undefined, 'data-item': i.id, 'data-parent': i.parent, 'data-flash': flash?.id === i.id ? flash.n : undefined, onAnimationEnd: () => setFlash(null) };
                    if (c.panel)
                        return (<Accordion key={i.id} {...marks} variant="plain" headingLevel={3} className="setp__row setp__acc" items={[{ value: i.id, content: node,
                            title: <span className="ok-row__text"><span className="ok-row__label">{hl(label, query)}</span>{desc && <span className="ok-row__desc">{desc}</span>}</span> }]}/>);
                    const ItemRow = i.id.startsWith('perm-') ? PermissionRow : Row;
                    return (<ItemRow key={i.id} {...marks} className={c.className ? `setp__row ${c.className}` : 'setp__row'} label={hl(label, query)} description={desc} stack={c.stack}>
                      {node}
                    </ItemRow>);
                })}
              </Group>
            </section>);
        })}
        {empty && (<div className="setp__empty">
            <Icon name="search"/>
            <p>{tr('没有找到与“{0}”相关的设置', query.trim())}</p>
          </div>)}
      </div>
    </div>);
}
