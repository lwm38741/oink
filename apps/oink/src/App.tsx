import { useEffect, useState } from 'react';
import { Confirmer, OinkProvider, Toaster, mergeRefs, toast } from 'oink-ui';
import { ApiFailure, api, shell } from './api/client';
import { agent, reportBackendFailure, start, useAgent } from './api/store';
import { inTauri } from './api/transport';
import { presentControls, resourceAction } from './devices/project';
import { useGrant } from './settings/useGrant';
import { DeviceList } from './devices/DeviceList';
import { PauseGlyph } from './devices/icons';
import { SideContextMenu, type SideContextMenuProps } from './devices/DeviceMenu';
import type { DeviceControlFailure, DeviceControlReply } from './api/cards';
import { ControlActions, type ControlAction } from './devices/controlActions';
import { controlCommand, controlObservation, refusalFor, volumeFacts } from './devices/controlPlan';
import { canDisableInput, toggleShare } from './devices/data';
import type { ShareKind, ShareValue } from './devices/data';
import type { SpeakerAction, MicrophoneAction } from './devices/VolumeRow';
import { StartupPanel } from './window/StartupPanel';
import { DesktopWindow } from './window/DesktopWindow';
import { ResizeEdges } from './window/ResizeEdges';
import { StatusNotices } from './window/StatusNotices';
import { observePanel } from './window/panel';
import { revealWhenReady } from './window/ready';
import { LeaveDialog } from './devices/LeaveDialog';
import { AddressDialog } from './devices/AddressDialog';
import { useAddressEditor } from './devices/useAddressEditor';
import { AddHead, AddPanel, RequestsGroup, SelfInfo } from './pairing/AddPanel';
import { PairDialog } from './pairing/PairDialog';
import { usePairing } from './pairing/usePairing';
import { SettingsNav } from './settings/SettingsNav';
import { SettingsPage, type SettingsJump, type PermState } from './settings/SettingsPage';
import { usePreferences } from './settings/model';
import type { PermissionId } from './settings/prefs';
import type { SectionId } from './settings/schema';
import { problemText, tr, useLanguage } from './i18n';
import { version } from './version';
import './settings/settings.css';
async function windowAction(action: 'minimize' | 'toggleMaximize' | 'close') {
    if (!inTauri)
        return;
    const { getCurrentWindow } = await import('@tauri-apps/api/window');
    await getCurrentWindow()[action]();
}
export function App() {
    const state = useAgent();
    const language = useLanguage();
    const prefs = usePreferences();
    const view = new URLSearchParams(location.search).get('view') ?? 'main';
    const pairing = usePairing(view === 'main');
    const platform = state.boot?.platform === 'windows' ? 'win' : 'mac';
    const [controlTargets,setControlTargets]=useState<ReadonlyMap<string,ControlAction[]>>(()=>new Map());
    const [controls]=useState(()=>new ControlActions({
        read:(device,action)=>controlObservation(agent.get().cards,device,action),
        send:async(requestId,device,action)=>{
            const cards=agent.get().cards,card=cards?.cards.find(c=>c.device===device);
            const refused=(reason:DeviceControlFailure):DeviceControlReply=>({type:'device_control_completed',data:{requestId,result:{outcome:'refused',reason,unknownCode:null}}});
            if(!card)return refused('offline');
            if(action.kind==='card'&&action.resource==='screen'&&action.desired==='locked'){
                await api.lockFocusTo(device);
                return {type:'device_control_completed',data:{requestId,result:{outcome:'applied'}}};
            }
            if(action.kind==='speakerVolume'||action.kind==='microphoneVolume'){
                const facts=volumeFacts(cards,device,action.kind==='microphoneVolume');
                if(!facts)return refused('stale_revision'); // rebase if facts changed since observation
                if(action.kind==='speakerVolume'?facts.exit!==action.output:card.status?.microphone?.mode!=='source')return refused('route_changed');
                return facts.exit?api.setExitVolume(requestId,facts.token,action.volume,action.muted)
                    :api.setForwardingControls(requestId,facts.token,action.volume,action.muted,action.deferPersistence===true);
            }
            const command=controlCommand(card,action);
            if(command?.kind!=='invoke')return refused(refusalFor(command,action));
            return api.invokeCard(requestId,command.token);
        },
        refresh:()=>agent.query('cards',api.deviceCards),show:setControlTargets,fail:(reason,action)=>{
            if(action.kind==='microphone'||action.kind==='microphoneVolume') {
                toast.danger({title:tr('无法更改麦克风设置'),description:problemText(reason)});
            } else agent.fail(reason);
        },
    }));
    useEffect(()=>agent.onEvent(event=>{
        if(event.type==='emergency_stop'){controls.clear();return;}
        return event.type==='device_control_completed'&&controls.complete(event.data.requestId,event.data.result);
    }),[controls]);
    useEffect(()=>()=>controls.dispose(),[controls]);
    useEffect(()=>{controls.snapshot();},[state.cards,controls]);
    const devices=presentControls(state.cards,controlTargets,state.permissions);
    // Native/menu callbacks may run again before React renders. Always build the
    // next toggle from the newest intent, never a captured render's old value.
    const currentDevices=()=>presentControls(agent.get().cards,controls.targets(),agent.get().permissions);
    const self = devices.find(d => d.group === 'self');
    const remotePaused = platform === 'win' && self?.pauseReason === 'remote_desktop';
    const [navOpen, setNavOpen] = useState(true);
    const [maximized,setMaximized] = useState(false);
    const [windowActive,setWindowActive] = useState(true);
    const [navMode, setNavModeState] = useState<'devices' | 'add' | 'settings'>('devices');
    const [navSwitched,setNavSwitched] = useState(false);
    const [query, setQuery] = useState('');
    const [section, setSection] = useState<SectionId>('general');
    const [jump, setJump] = useState<SettingsJump | null>(null);
    const [selectedDevice, setSelectedDevice] = useState<string | null>(null);
    const [leaveId, setLeaveId] = useState<string | null>(null);
    const address = useAddressEditor();
    const [winEl, setWinEl] = useState<HTMLDivElement | null>(null);
    const setNavMode = (mode: typeof navMode) => {
        if (mode === navMode) return;
        setNavSwitched(true); setNavModeState(mode);
        winEl?.querySelector('.win__side-clip')?.scrollTo({top:0});
    };
    const clearSelection = () => setSelectedDevice(null);
    useEffect(() => { void start(view); }, []);
    useEffect(() => view !== 'panel' && inTauri ? revealWhenReady(() => { void shell.ready().catch(() => agent.fail('unavailable')); }) : undefined, [view]);
    useEffect(() => {
        if(!inTauri)return;
        let stopped=false;const stops:Array<()=>void>=[];
        void import('@tauri-apps/api/window').then(async ({getCurrentWindow})=>{
            const window=getCurrentWindow();
            // macOS zoom keeps a floating shell; fullscreen and Windows
            // maximization fill the desktop without a gutter or corners.
            const update=async()=>setMaximized(await window.isFullscreen() || (await window.isMaximized() && state.boot?.platform === 'windows'));
            await update();
            const resized=await window.onResized(()=>{void update();});
            const focused=await window.onFocusChanged(event=>setWindowActive(event.payload));
            if(stopped){resized();focused();}else stops.push(resized,focused);
        });
        return()=>{stopped=true;stops.forEach(stop=>stop());};
    },[state.boot?.platform]);

    useEffect(() => {
        if (view !== 'panel' || !winEl || !self || !prefs.local) return;
        return observePanel(winEl);
    }, [view,winEl,self?.id,!!prefs.local]);
    useEffect(() => {
        if (state.boot?.platform === 'windows' && prefs.local) void shell.setStatusIcon(prefs.local.show_status_icon).catch(() => agent.fail('unavailable'));
    }, [state.boot?.platform,prefs.local?.show_status_icon]);
    useEffect(() => {if(prefs.local)void shell.setLogLevel(prefs.local.log_level).catch(()=>agent.fail('unavailable'));},[prefs.local?.log_level]);
    useEffect(() => {if(prefs.local)void shell.setLanguage(prefs.local.ui_language).catch(()=>agent.fail('unavailable'));},[prefs.local?.ui_language]);
    useEffect(() => {
        void shell.liveViews({stats:false,card_signals:view==='main'||view==='panel'}).catch(()=>agent.fail('unavailable'));
    },[view]);
    const fail = reportBackendFailure;
    const permissionPage = () => { setNavMode('settings'); setNavOpen(true); setJump({ section: 'permissions', n: Date.now() }); };
    const invoke = async (id: string, resource: string, desired: string | boolean | number) => {
        const card = agent.get().cards?.cards.find(c => c.device === id);
        if (resource === 'speaker') {
            controls.set(id,{kind:'speaker',mode:desired as 'unused'|'forwarding'|'exit'});return;
        }
        if (resource === 'screen' && desired === 'locked') {
            controls.set(id,{kind:'card',resource:'screen',desired});return;
        }
        if (!card)
            return;
        const action = resourceAction(card, resource, desired);
        if (action?.kind === 'open_permissions') {
            permissionPage();
            return;
        }
        if (action?.kind !== 'invoke') {
            agent.fail(action?.kind === 'unavailable' ? action.reason : 'unsupported');
            return;
        }
        controls.set(id,{kind:'card',resource:resource as Extract<ControlAction,{kind:'card'}>['resource'],desired});
    };
    const changeShare = (id: string, kind: ShareKind, desired: ShareValue) => { void invoke(id, kind, desired); };
    const toggle = (id: string, kind: ShareKind, click: 'single' | 'double' = 'single') => {
        const d = currentDevices().find(d => d.id === id);
        if (!d) return;
        if (kind === 'speaker') {
            controls.set(id, {kind:'speaker', mode:click==='double'?(d.speaker.mode==='exit'?'unused':'exit'):d.speaker.mode==='unused'?'forwarding':'unused'});
            return;
        }
        if (click === 'double' && (kind === 'keyboard' || kind === 'mouse')) {
            if (canDisableInput(d, kind)) void invoke(id, kind, 'disabled');
            return;
        }
        const next = toggleShare(d, kind);
        if (!next) { permissionPage(); return; }
        void invoke(id, kind, next[kind] as ShareValue);
    };
    const speaker = (id: string, action: SpeakerAction) => {
        const d=currentDevices().find(d=>d.id===id);
        if(!d)return;
        controls.set(id,{kind:'speakerVolume',output:d.speaker.mode==='exit',volume:action.type==='mute'?d.speaker.volume:action.value,
            muted:action.type==='mute'?!d.speaker.muted:false,final:action.type==='mute'||action.final===true,
            deferPersistence:action.type==='volume'&&action.dragging===true&&d.speaker.mode!=='exit'});
    };
    const microphone = (id:string,action:MicrophoneAction)=>{
        const d=currentDevices().find(d=>d.id===id);
        if(!d)return;
        const install=()=>{setNavMode('settings');setNavOpen(true);setJump({section:'audio',item:'virtualMicrophone',n:Date.now()});};
        if(action==='install') {if(d.group==='self')install();return;}
        if(action==='receive' && !d.microphone?.virtualReady || action==='shared' && !d.microphone?.permissionGranted) {
            const receive=action==='receive';
            // Settings only manage this device, so a remote fix names the device instead of offering a button.
            if(d.group!=='self') {
                toast.warning({title:receive?tr('请在 {0} 上安装虚拟麦克风',d.name):tr('请在 {0} 上授予麦克风权限',d.name)});
                return;
            }
            toast.warning({title:receive?tr('未安装虚拟麦克风'):tr('未获取麦克风权限'),
                action:{label:receive?tr('安装'):tr('授权'),onClick:receive?install:()=>grantDevicePermission(id,'microphone')}});
            return;
        }
        if(action==='shared'||action==='local'||action==='receive') {
            controls.set(id,{kind:'microphone',mode:action==='shared'?'source':action==='local'?'muted':'receiver'});return;
        }
        if(!d.microphone)return;
        controls.set(id,{kind:'microphoneVolume',volume:action.type==='mute'?d.microphone.volume:action.value,
            muted:action.type==='mute'?!d.microphone.muted:false,final:action.type==='mute'||action.final===true});
    };
    const grantDevicePermission=(id:string,kind:'input_monitoring'|'microphone')=>{
        if(!state.cards?.cards.some(c=>c.device===id&&c.isSelf))return;
        void api.requestPermission(kind).then(()=>agent.query('permissions',api.permissions)).catch(error=>{
            if(kind==='microphone')toast.danger({title:tr('无法更改麦克风设置'),description:problemText(error instanceof ApiFailure?error.problem.code:'backend_failed')});
            else fail(error);
        });
    };
    const grant = async (id: PermissionId) => {
        if (id === 'audio')
            await api.requestPermission('audio_capture');
        else
            await api.requestPermission(id === 'input' ? 'input_monitoring' : id === 'network' ? 'local_network' : id);
    };
    const openPermissionSettings = async (id: PermissionId) => {
        await api.openPermissionSettings(id === 'input' ? 'input_monitoring' : id === 'network' ? 'local_network' : id === 'audio' ? 'audio_capture' : 'accessibility');
    };
    const accessibilityGrant = useGrant(grant, openPermissionSettings);
    const menu: Omit<SideContextMenuProps, "children"> = {
        devices, onScreensHidden: (id, hidden) => changeShare(id, "screen", hidden ? "disabled" : "shared"),
        requests: pairing.requests, nearby: pairing.nearby, onShare: changeShare,
        onGameMode: (id, mode) => { void invoke(id, 'game', mode); }, onSpeaker: speaker, onMicrophone: microphone, onGrantPermission: grantDevicePermission,
        onPause: (id, paused) => { void invoke(id, 'pause', paused); }, onLeave: setLeaveId,
        onEditAddress: id => { const device=devices.find(d=>d.id===id); if(device)void address.open(device); },
        onShowWindow: () => { void shell.open('main').catch(fail); },
        onQuit: () => { void shell.quit().catch(fail); },
        onAccept: req => { if(view==='panel')void shell.open('main').then(()=>pairing.actions.accept(req)).catch(fail);else pairing.actions.accept(req); }, onReject: req => { void pairing.actions.reject(req).catch(fail); },
        onPair: p => { void pairing.actions.connect(p).catch(fail); },
    };
    const permissions: Record<PermissionId, PermState> = {
        accessibility: 'unknown', input: 'unknown', network: 'unknown', audio: 'unknown',
    };
    for (const [id, kind] of [['accessibility','accessibility'],['input','input_monitoring'],['network','local_network']] as const) {
        const permission = state.permissions.find(p => p.kind === kind)?.state;
        permissions[id] = permission === 'Granted' ? 'granted' : permission === 'NotApplicable' ? 'not_required' : permission === 'NotGranted' ? 'not_granted' : permission === 'NotDetermined' ? 'not_determined' : permission === 'Denied' ? 'denied' : 'unknown';
    }
    // Only show this row after the backend has advertised its applicability.
    // Otherwise macOS 14 can briefly show it while the initial query is pending.
    if (!state.permissions.some(p => p.kind === 'local_network')) permissions.network = 'not_required';
    const localStatus = state.cards?.cards.find(card => card.section === 'this_device')?.status;
    if ([localStatus?.mouse.fault?.code, localStatus?.keyboard.fault?.code].includes('capture_unavailable')) {
        if (permissions.accessibility === 'granted') permissions.accessibility = 'restart_required';
        if (permissions.input === 'granted') permissions.input = 'restart_required';
    }
    const capturePermission = state.audio?.capture_permission;
    if (capturePermission) permissions.audio = capturePermission === 'authorized' ? 'granted' : capturePermission === 'not_required' ? 'not_required' : capturePermission === 'not_requested' ? 'not_determined' : capturePermission === 'unknown' ? 'unknown' : 'denied';
    const body = view === "panel" ? <div className="native-panel" ref={setWinEl}><SideContextMenu {...menu} standalone>{null}</SideContextMenu></div>
                    : <SideContextMenu {...menu}>
      <DesktopWindow ref={mergeRefs(setWinEl)} platform={platform}
        state={{ maximized, minimized: false, closed: false }} active={windowActive} title={"KVM Lite"} onMinimize={() => { void windowAction('minimize'); }} onToggleMaximize={() => { void windowAction('toggleMaximize'); }} onClose={() => { void windowAction('close'); }} onActivate={() => { }} navOpen={!remotePaused && navOpen} onSideBlank={clearSelection} fullWidth={!remotePaused && navMode !== "settings"} pages={{ add: navMode === 'add', settings: navMode === 'settings' }} onSideAction={action => { if (action === 'quit') {
                            void shell.quit().catch(fail);
                    }
                    else if (!remotePaused) {
                        setNavOpen(true);
                        setNavMode(navMode === action ? 'devices' : action);
                    } }} version={(state.boot?.version ?? version) + " Lite"} sideExtra={navMode === 'add' ? <SelfInfo container={winEl}/> : null}  titleCenter={self?.paused ? <span className="win__paused"><PauseGlyph/>{tr('共享已暂停')}</span> : null} navBack={!remotePaused && platform === 'win' && navMode !== 'devices' ? { title: navMode === 'add' ? tr('添加设备') : tr('设置'), label: tr('返回设备列表'), onBack: () => setNavMode('devices') } : null} nav={collapsed => remotePaused ? null : <>
          <div className="nav-stack">
            {platform === 'win' && <RequestsGroup pairing={pairing} collapsed={collapsed} onExpand={() => setNavOpen(true)} hidden={navMode === 'settings'}/>}
            <div className="nav-view" key={navMode} data-view={navMode} data-anim={navSwitched ? '' : undefined}>{platform === 'mac' && <><AddHead open={navMode !== 'devices'} title={navMode === 'add' ? tr('添加设备') : tr('设置')} onBack={() => setNavMode('devices')}/><RequestsGroup pairing={pairing} collapsed={collapsed} onExpand={() => setNavOpen(true)} hidden={navMode === 'settings'}/></>}{navMode === 'add' ? <AddPanel pairing={pairing}/> : navMode === 'settings' ? <SettingsNav platform={platform} query={query} onQuery={setQuery} active={section} onJump={id => setJump({ section: id, n: Date.now() })}/> : <DeviceList onGrantPermission={grantDevicePermission} onGrantAccessibility={() => { void accessibilityGrant.grant('accessibility'); }} devices={devices} selectedId={selectedDevice} onSelect={id => { setNavOpen(true); setSelectedDevice(selectedDevice === id ? null : id); }} onToggle={toggle} onPause={menu.onPause} onSpeaker={menu.onSpeaker} onMicrophone={menu.onMicrophone} collapsed={collapsed} now={Date.now()} onReorder={(id, placement) => api.moveDeviceOrder(id, placement)}/>}</div>
          </div>
        </>}>
        {remotePaused && <StartupPanel raw="rdp"/>}
        {!remotePaused && navMode === "settings" && <SettingsPage open platform={platform} api={prefs} query={query} jump={jump} onActive={setSection} perms={permissions} onGrant={grant} onOpenPermissionSettings={openPermissionSettings} onLog={() => {}}/>}
      </DesktopWindow>
    </SideContextMenu>;
    // oink-ui ships built-in component strings (default aria labels, key names)
    // in zh-CN and en-US only; Japanese and Korean use its English strings.
    return <OinkProvider locale={language === 'zh-Hans' ? 'zh-CN' : 'en-US'} defaultAccent="pink">
    <div className="oink-app" data-home={!remotePaused && navMode !== "settings" ? "" : undefined} data-view={view} data-platform={platform} data-edge-to-edge={maximized ? "" : undefined}>
      {view === 'main' && <div className="win-shadow" aria-hidden="true"><div className="win-shadow__shape"/></div>}
      {body}{view === 'main' && !maximized && <ResizeEdges platform={platform}/>}{(view==='main'||view==='panel')&&<StatusNotices/>}
      {winEl && <><PairDialog pairing={pairing} container={winEl}/>
        <LeaveDialog device={devices.find(d => d.id === leaveId) ?? null} container={winEl} onCancel={() => setLeaveId(null)} onConfirm={() => { const d = devices.find(d => d.id === leaveId); if (d)
            void (d.group === 'self' ? api.leaveGroup() : api.removeMember(d.id)).then(() => setLeaveId(null)).catch(fail); }}/>
      </>}
      <AddressDialog device={address.device} addresses={address.addresses} container={winEl} pending={address.pending} problem={address.problem} onCancel={address.cancel} onConfirm={(d,ip,port)=>{void address.save(d,ip,port);}}/>
      <Confirmer />{winEl && <Toaster container={winEl} position="bottom-right" mobilePosition="bottom-right" max={3} />}
    </div>
  </OinkProvider>;
}
