import { useEffect, useRef, useState } from 'react';
import { api, call } from '../api/client';
import { toFailure } from '../api/transport';
import { agent, useAgent } from '../api/store';
import type { InputTransform, KeyboardMapping } from '../api/types';
import { setLanguage } from '../i18n';
import { shortcutId } from './Shortcuts';
import { DEFAULT_PREFS, presetMap, type Prefs, type PrefsApi, type KeyMap } from './prefs';

export type LocalPreferences = import('../api/cards').UiPreferences;
const hid = (usage:number) => (7 << 16) | usage;
const usage: Record<string,number> = {delete:hid(76),backspace:hid(42),control:hid(224),ctrl:hid(224),shift:hid(225),option:hid(226),alt:hid(226),command:hid(227),win:hid(227),caps:hid(57),fn:0xff0003,none:0,rightCtrl:hid(228),rightShift:hid(229),rightAlt:hid(230),rightWin:hid(231)};
const keyCode = (key:string) => usage[key] ?? Number(key.replace(/^hid:/,''));
export function editTransform(current: InputTransform, platform: 'mac'|'win', prefs: Prefs, reverseWheel?: boolean): InputTransform {
  const target = platform === 'mac' ? 'windows' : 'macos';
  const previous=current[target].keyboard, map=prefs.keyCustom[platform];
  const entries=Object.entries(map.keys);
  if(platform==='mac'&&prefs.allowFnMapping&&!entries.some(([from])=>from==='fn'))entries.push(['fn','ctrl']);
  // Oink transmits HID usages, so the right-hand keys need their own rows.
  const bindings = entries.flatMap(([source, target]) => {
    const from = usage[source], to = keyCode(target);
    if (platform !== 'mac' || !['command','option','control','shift'].includes(source)) return [{from, to}];
    const right = to >= hid(224) && to <= hid(227) ? to + 4 : to;
    return [{from, to}, {from: from + 4, to: map.right?.[source] ?? right}];
  });
  const edited = new Set(bindings.map(m => m.from));
  // The saved table owns all custom entries, including hidden keys and disabled
  // Fn/Caps assignments. Preset tables are active outputs, never this backup.
  const priorCustom=previous.preset==='custom'?previous.table:previous.saved_custom?.table??[];
  const rememberedFn=platform==='mac'&&previous.preset==='custom'&&!priorCustom.some(m=>m.from===usage.fn)?previous.saved_custom?.table.filter(m=>m.from===usage.fn)??[]:[];
  const customTable=[...[...priorCustom,...rememberedFn].filter(m=>!edited.has(m.from)),...bindings];
  const saved=prefs.keyPreset==='custom'||prefs.keyCustomTouched[platform]?{
    table:customTable,caps_hold:map.capsLong===undefined?null:keyCode(map.capsLong),caps_split:prefs.capsSplit,allow_fn:platform==='mac'&&prefs.allowFnMapping,
  }:previous.saved_custom;
  const presetEntries=prefs.keyPreset==='custom'?[]:Object.entries(presetMap(platform,prefs.keyPreset).keys).map(([from,to])=>({from:usage[from],to:keyCode(to)}));
  const table=prefs.keyPreset==='custom'
    ?customTable.filter(m=>platform!=='mac'||prefs.allowFnMapping||m.from!==usage.fn)
    :presetEntries.flatMap(m=>m.from>=hid(224)&&m.from<=hid(227)&&m.to>=hid(224)&&m.to<=hid(227)?[m,{from:m.from+4,to:m.to+4}]:[m]);
  const keyboard:KeyboardMapping={preset:prefs.keyPreset==='custom'?'custom':prefs.keyPreset==='mac'?'mac_feel':'win_feel',table,saved_custom:saved,
    caps_tap_hold:prefs.keyPreset==='custom'&&prefs.capsSplit&&map.capsLong!==undefined?{tap:keyCode(map.keys.caps??'caps'),hold:keyCode(map.capsLong)}:null};
  if(keyboard.caps_tap_hold)keyboard.table=table.filter(m=>m.from!==usage.caps);
  const result = {...current,[target]:{...current[target],keyboard}};
  return reverseWheel === undefined ? result : editWheelDirection(result, reverseWheel);
}

// A source wheel setting applies to both targets. A wheel-only write must never
// rebuild keyboard tables, including layouts provided by older clients.
export function editWheelDirection(current: InputTransform, reverse_wheel: boolean): InputTransform {
  return {
    ...current,
    macos: {...current.macos, reverse_wheel},
    windows: {...current.windows, reverse_wheel},
    overrides: current.overrides.filter(o=>o.keyboard!==null).map(o=>({...o,reverse_wheel:null})),
  };
}
/** Decode the source-owned table without inventing a disabled Fn identity mapping. */
export function readKeyboardMapping(keyboard: KeyboardMapping, platform: 'mac'|'win') {
  const destinationNames=platform==='mac'?['backspace','delete','ctrl','win','alt','shift','caps','none','rightCtrl','rightShift','rightAlt','rightWin']:['control','option','command','shift','caps','none'];
  const saved=keyboard.saved_custom,activeCustom=keyboard.preset==='custom';
  // Old writers preserve unknown metadata but can still edit the active table.
  // In Custom, that table wins; the backup only supplies disabled assignments.
  const table=activeCustom?keyboard.table:saved?.table??keyboard.table;
  const rememberedFn=saved?.table.find(m=>m.from===usage.fn);
  const allowFnMapping=platform==='mac'&&(activeCustom?keyboard.table.some(m=>m.from===usage.fn):saved?.allow_fn??false);
  const sourceNames=platform==='mac'?['backspace','delete','control','option','command','shift','caps',...(table.some(m=>m.from===usage.fn)||rememberedFn?['fn']:[])]:['ctrl','win','alt','shift','caps'];
  const name=(code:number)=>destinationNames.find(n=>usage[n]===code)??`hid:${code}`;
  const caps=activeCustom||!saved?keyboard.caps_tap_hold:null,hold=caps?.hold??saved?.caps_hold;
  const map:KeyMap={keys:Object.fromEntries(sourceNames.map(n=>[n,name(caps&&n==='caps'?caps.tap:table.find(m=>m.from===usage[n])?.to??(n==='fn'?rememberedFn?.to:undefined)??usage[n])])),capsLong:hold==null?undefined:name(hold)};
  if (platform === 'mac') {
    for (const source of ['control','shift','option','command']) {
      const right = table.find(m=>m.from===usage[source]+4)?.to;
      if (right === undefined) continue;
      const left = keyCode(map.keys[source]);
      if (right !== (left >= hid(224) && left <= hid(227) ? left + 4 : left)) {
        (map.right ??= {})[source] = right;
      }
    }
  }
  const keyPreset=keyboard.preset==='mac_feel'?'mac' as const:keyboard.preset==='win_feel'?'win' as const:'custom' as const;
  return {map,keyPreset,allowFnMapping,capsSplit:activeCustom?!!keyboard.caps_tap_hold:saved?.caps_split??!!keyboard.caps_tap_hold,hasCustom:!!saved||activeCustom};
}
export function usePreferences(): PrefsApi {
  const state = useAgent();
  const [prefs,setPrefs] = useState(DEFAULT_PREFS);
  const [transform,setTransform] = useState<InputTransform|null>(null);
  // The keymap is editable only once prefs show the loaded transform: the
  // effect below decodes it one render after it arrives.
  const [shownTransform,setShownTransform] = useState<InputTransform|null>(null);

  const [pending,setPending] = useState(false);
  const busy = useRef(false), queued = useRef<Prefs|null>(null), committed = useRef(prefs), latest = useRef(prefs);
  latest.current = prefs;
  const local = state.localPreferences;
  const platform = state.boot?.platform === 'windows' ? 'win' : 'mac';
  useEffect(()=>{
    void api.group().then(group=>setTransform(group.members.find(m=>m.is_self)?.input_transform??null)).catch(()=>{});
    const refresh = () => {void Promise.allSettled([agent.query('launch',api.launchAtLoginStatus)]);};
    window.addEventListener('focus',refresh); return () => window.removeEventListener('focus',refresh);
  },[]);
  useEffect(()=>agent.onEvent(event=>{if(event.type==='group')setTransform(event.data.members.find(m=>m.is_self)?.input_transform??null);else if(event.type==='input_transform_edited')void api.group().then(group=>setTransform(group.members.find(m=>m.is_self)?.input_transform??null)).catch(()=>{});}),[]);
  useEffect(()=>{
    if(local) setLanguage(local.ui_language);
    if(busy.current)return;
    setPrefs(p=>{
      const next:Prefs={...p,
        ...(local?{showInMenuBar:local.show_status_icon,logLevel:local.log_level,logMaxMb:String(local.log_max_mb)}:{}),
        ...(state.input?{pollLimit:state.input.event_frequency==='unlimited'?'none':state.input.event_frequency.slice(2) as Prefs['pollLimit'],touchpadInject:state.input.touchpad_injection_enabled,nativeMultifinger:state.input.native_multifinger??true,macScrollFeel:state.input.mac_scroll_feel,forwardWheelByLines:state.input.forward_wheel_by_lines??true,forwardInjectedInput:state.input.forward_injected_input??true,takeForegroundOnLeave:state.input.take_foreground_on_leave??false,quickerCompat:state.input.quicker_compat??false,pointerGain:state.input.device_gain,
          shortcuts:{...Object.fromEntries(Object.entries(p.shortcuts).filter(([id])=>!id.startsWith('move:'))),...Object.fromEntries(state.input.hotkeys.filter(h=>shortcutId(h)).map(h=>[shortcutId(h),{on:h.enabled,keys:h.keys.map(k=>k==='Ctrl'?'Control':k).join('+')}]))}} as const:{}),
        ...(state.audio?{audioEncodingQuality:state.audio.settings.quality??'quality',keepLocalPlayback:state.audio.settings.keep_local_playback,audioDevice:state.audio.settings.receive_output??'default'}:{}),
        ...(state.launch?{launchAtLogin:state.launch.state==='enabled'||state.launch.state==='requires_approval'}:{}),
      }; committed.current=next; return next;
    });
  },[local,state.input,state.audio,state.launch,pending]);
  useEffect(()=>{
    if(!transform||busy.current)return;
    const target=platform==='mac'?'windows':'macos',keyboard=transform[target].keyboard;
    const decoded=readKeyboardMapping(keyboard,platform);
    setPrefs(p=>{const next={...p,keyPreset:decoded.keyPreset,scrollInvert:transform[platform==='mac'?'macos':'windows'].reverse_wheel,capsSplit:decoded.capsSplit,allowFnMapping:decoded.allowFnMapping,
      keyCustom:{...p.keyCustom,[platform]:decoded.map},keyCustomTouched:{...p.keyCustomTouched,[platform]:decoded.hasCustom}};
      committed.current=next;return next;});
    setShownTransform(transform);
  },[transform,platform,pending]);
  const save = async(next:Prefs):Promise<void>=>{
    setPrefs(next);
    if(busy.current){queued.current=next;return;}
    busy.current=true;setPending(true);
    const previous=committed.current;
    const changed=(key:keyof Prefs)=>JSON.stringify(next[key])!==JSON.stringify(previous[key]);
    try{
      const current=agent.get(), appliedLocal=current.localPreferences;
      if(changed('launchAtLogin')){await agent.query('launch',()=>api.setLaunchAtLogin(next.launchAtLogin));next={...next,launchAtLogin:['enabled','requires_approval'].includes(agent.get().launch?.state??'')};}
      if((['pollLimit','touchpadInject','nativeMultifinger','macScrollFeel','forwardWheelByLines','forwardInjectedInput','takeForegroundOnLeave','quickerCompat','pointerGain','shortcuts'] as const).some(changed)){
        if(!current.input)throw new Error('unavailable');
        await api.setInputSettings({
          ...(changed('pollLimit')?{event_frequency:next.pollLimit==='none'?'unlimited':`hz${next.pollLimit}`}:{}),
          ...(changed('touchpadInject')?{accept_contacts:next.touchpadInject}:{}),
          ...(changed('nativeMultifinger')?{native_multifinger:next.nativeMultifinger}:{}),
          ...(changed('macScrollFeel')?{mac_scroll_feel:next.macScrollFeel}:{}),
          ...(changed('forwardWheelByLines')?{forward_wheel_by_lines:next.forwardWheelByLines}:{}),
          ...(changed('forwardInjectedInput')?{forward_injected_input:next.forwardInjectedInput}:{}),
          ...(changed('takeForegroundOnLeave')?{take_foreground_on_leave:next.takeForegroundOnLeave}:{}),
          ...(changed('quickerCompat')?{quicker_compat:next.quickerCompat}:{}),
          ...(changed('pointerGain')?{device_gain:next.pointerGain}:{}),
          ...(changed('shortcuts')?{hotkeys:current.input.hotkeys.map(h=>{const key=shortcutId(h),shortcut=key?next.shortcuts[key]:null;return shortcut?{...h,enabled:shortcut.on,keys:shortcut.keys.split('+').filter(Boolean).map(k=>k==='Control'?'Ctrl':k)}:h;})}:{}),
        });
      }
      if(changed('audioEncodingQuality')||changed('keepLocalPlayback')||changed('audioDevice')){
        if(!current.audio)throw new Error('unavailable');
        await api.setAudioSettings({...(changed('audioEncodingQuality')?{quality:next.audioEncodingQuality}:{}),...(changed('keepLocalPlayback')?{keep_local_playback:next.keepLocalPlayback}:{}),...(changed('audioDevice')?{receive_output:next.audioDevice==='default'?null:next.audioDevice}:{})});
      }
      if((['showInMenuBar','logLevel','logMaxMb'] as const).some(changed)){
        if(!appliedLocal)throw new Error('unavailable');
        await agent.query('localPreferences',()=>call<LocalPreferences>('set_ui_preferences',{settings:{...(changed('showInMenuBar')?{show_status_icon:next.showInMenuBar}:{}),...(changed('logLevel')?{log_level:next.logLevel}:{}),...(changed('logMaxMb')?{log_max_mb:Number(next.logMaxMb)}:{})}}));
      }
      const keyboardChanged = (['keyPreset','keyCustom','capsSplit','allowFnMapping'] as const).some(changed);
      if (keyboardChanged || changed('scrollInvert')) {
        if (!transform || !current.overview) throw new Error('unavailable');
        const edited = keyboardChanged
          ? editTransform(transform, platform, next, changed('scrollInvert') ? next.scrollInvert : undefined)
          : editWheelDirection(transform, next.scrollInvert);
        await api.setInputTransform(current.overview.this_device.id, edited);
        setTransform(edited);
      }
      committed.current=next;setPrefs(queued.current??next);
    }catch(error){setPrefs(previous);queued.current=null;const failure=toFailure(error);agent.fail(failure.problem.code,failure.detail);}
    finally{busy.current=false;setPending(false);const follow=queued.current;queued.current=null;if(follow)void save(follow);}
  };
  return{prefs,pending,launchStatus:state.launch,canEdit: key => {
      if(['showInMenuBar','logLevel','logMaxMb'].includes(key))return local!==null;
      if(['keymap','scrollInvert'].includes(key))return shownTransform!==null;
      if(['pollLimit','pointerGain','touchpadInject','nativeMultifinger','macScrollFeel','forwardWheelByLines','forwardInjectedInput','takeForegroundOnLeave','quickerCompat'].includes(key)||key.startsWith('sc-'))return state.input!==null;
      if(['audioEncodingQuality','audioDevice','keepLocalPlayback'].includes(key))return state.audio!==null;
      if(key==='launchAtLogin')return state.launch!==null;
      return true;
    },local,hasOverrides:(transform?.overrides.length??0)>0,
    confirmLaunchAtLogin:async enabled=>{await agent.query('launch',()=>api.setLaunchAtLogin(enabled));},
    set:(key,value)=>{void save({...latest.current,[key]:value});},setPrefs:update=>{void save(update(latest.current));},
  };
}
