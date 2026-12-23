import { tr } from '../i18n';
import { Icon } from 'oink-ui';
import type { ReactNode } from 'react';
import type { Platform } from '../window/DesktopWindow';
import { SHORTCUTS } from './Shortcuts';
export type SectionId = 'general' | 'input' | 'audio' | 'shortcuts' | 'permissions' | 'diagnostics';
type Text = string | ((p: Platform) => string);
export interface ItemMeta {
    id: string;
    label: Text;
    desc?: Text;
    keywords?: string;
    only?: Platform;
    parent?: string;
}
export interface SectionMeta {
    id: SectionId;
    title: string;
    icon: ReactNode;
    only?: Platform;
    items: ItemMeta[];
}
export const text = (t: Text | undefined, p: Platform) => (typeof t === 'function' ? t(p) : t ?? '');
const KeyboardIcon = () => (<Icon>
    <rect x="2.2" y="4.8" width="15.6" height="10.4" rx="2"/>
    <path d="M5.5 8.2h.01M8.5 8.2h.01M11.5 8.2h.01M14.5 8.2h.01M6.5 11.8h7"/>
  </Icon>);
const SpeakerIcon = () => (<Icon>
    <path d="M3 7.6h2.6L9.4 4.4v11.2L5.6 12.4H3z"/>
    <path d="M12.6 7.2a3.6 3.6 0 0 1 0 5.6M14.8 5a6.6 6.6 0 0 1 0 10"/>
  </Icon>);
const PulseIcon = () => <Icon><path d="M2.5 10.5h3.2l2-5 3.4 9 2-4h4.4"/></Icon>;
export const SECTIONS: SectionMeta[] = [
    {
        id: 'general',
        get title() {
            return tr('通用');
        },
        icon: <Icon name="settings"/>,
        items: [
            { id: 'launchAtLogin', get label() {
                    return tr('开机自动启动');
                }, get desc() {
                    return tr('登录系统后自动打开 KVM Lite，在后台保持连接');
                }, get keywords() { return tr('登录 启动项 自启'); } },
            {
                id: 'showInMenuBar', label: (p) => (p === 'mac' ? tr('在菜单栏展示') : tr('在系统托盘展示')),
                desc: (p) => (p === 'mac' ? tr('关掉窗口后，也能从菜单栏的图标打开菜单和界面') : tr('关掉窗口后，也能从任务栏右侧的托盘图标打开菜单和界面')),
                get keywords() { return tr('菜单栏 托盘 图标 tray'); },
            },
        ],
    },
    {
        id: 'input',
        get title() {
            return tr('键鼠');
        },
        icon: <KeyboardIcon />,
        items: [
            {
                id: 'keymap', label: (p) => (p === 'mac' ? tr('Windows 按键映射') : tr('macOS 按键映射')),
                desc: (p) => (p === 'mac' ? tr('用这台 Mac 的键盘控制 Windows 设备时，修饰键怎么对应') : tr('用这台电脑的键盘控制 Mac 时，修饰键怎么对应')),
                get keywords() { return tr('键盘 修饰键 快捷键 command option control ctrl alt win caps lock 大写 中英 输入法 映射'); },
            },
            { id: 'takeForegroundOnLeave', only: 'win', get label() { return tr('指针离开时接管前台'); }, get desc() { return tr('指针离开本机时，接管前台应用，避免本机运行读取物理按键的应用时，按键同时在两边生效。若部分应用在指针离开后行为异常，可关闭此开关。'); }, get keywords() { return tr('前台 窗口 游戏 捕获 点击 按键 全屏'); } },
            { id: 'forwardInjectedInput', only: 'win', get label() { return tr('转发程序注入的输入'); }, get desc() { return tr('关闭时，用本机控制其它设备时，本机其它程序注入的输入不转发至被控设备'); }, get keywords() { return tr('程序 注入 输入 转发 模拟 自动化 宏 辅助功能 SendInput computer use'); } },
            { id: 'quickerCompat', only: 'win', get label() { return tr('Quicker 兼容模式'); }, get desc() { return tr('使本机被控制时 Quicker 能正常使用'); }, get keywords() { return tr('Quicker 轮盘 手势 兼容'); } },
            { id: 'pointerGain', get label() {
                    return tr('被控时指针速度增益');
                }, get desc() {
                    return tr('其他设备控制本机时，指针移动速度的倍率');
                }, get keywords() { return tr('鼠标 速度 灵敏度 加速'); } },
            { id: 'pollLimit', get label() {
                    return tr('指针事件频率上限');
                }, get desc() {
                    return tr('限制发给其他设备的指针移动事件频率，降低网络和 CPU 占用');
                }, get keywords() { return tr('鼠标 回报率 hz 频率'); } },
            { id: 'scrollInvert', get label() {
                    return tr('鼠标滚轮反转');
                }, get desc() {
                    return tr('在使用本机鼠标时，反转滚轮滚动方向');
                }, get keywords() { return tr('滚动 方向 自然滚动'); } },
            { id: 'forwardWheelByLines', get label() { return tr('按行转发滚轮事件'); }, get desc() { return tr('开启时，被控机一次滚动的行数与本机一致；关闭时，受被控机自身滚动设置影响。如部分应用滚动出现异常，请关闭此开关。'); }, get keywords() { return tr('滚动 方向 自然滚动'); } },
            { id: 'touchpadInject', get label() {
                    return tr('注入原生触摸板事件');
                }, get desc() {
                    return tr('关闭后，手势改用快捷键映射，双指滚动改用鼠标滚轮');
                }, get keywords() { return tr('触控板 手势 precision touchpad'); }, only: 'win' },
            { id: 'nativeMultifinger', parent: 'touchpadInject', get label() { return tr('注入原生多指手势'); }, get desc() { return tr('关闭后，缩放和多指手势改用快捷键映射；不影响双指滚动'); }, get keywords() { return tr('触控板 多指 手势 缩放 捏合 快捷键 原生 precision touchpad'); }, only: 'win' },
            { id: 'macScrollFeel', parent: 'touchpadInject', get label() { return tr('模拟 Mac 触摸板滚动'); }, get desc() { return tr('被 Mac 的触摸板操控时，还原其双指滚动手感'); }, get keywords() { return tr('触控板 滚动 Mac macOS 双指 手感 惯性'); }, only: 'win' },
        ],
    },
    {
        id: 'audio',
        get title() {
            return tr('音频');
        },
        icon: <SpeakerIcon />,
        items: [
            { id: 'audioEncodingQuality', get label() { return tr('音频质量'); }, get desc() { return tr('决定转发音频到其它设备时使用的编码参数，更高质量可能引入更大延迟或带宽需求'); } },
            { id: 'audioDevice', get label() {
                    return tr('音频输出设备');
                }, get desc() {
                    return tr('音频转发到本机时，用哪个设备播放');
                }, get keywords() { return tr('扬声器 耳机 声音 出口'); } },
            { id: 'keepLocalPlayback', get label() {
                    return tr('转发同时保持本机播放');
                }, get desc() {
                    return tr('音频发送到其他设备时，本机扬声器/耳机保持播放');
                }, get keywords() { return tr('转发 声音 本机'); } },
            { id: 'virtualMicrophone', get label() { return tr('虚拟麦克风'); }, get keywords() { return tr('麦克风'); } },
            { id: 'microphoneInput', get label() { return tr('共享的麦克风'); }, get desc() { return tr('选择本机共享到其他设备的麦克风'); }, get keywords() { return tr('麦克风 输入 录音 来源 系统默认'); } },
        ],
    },
    {
        id: 'shortcuts',
        get title() {
            return tr('快捷键');
        },
        icon: <Icon name="command"/>,
        items: SHORTCUTS.map((s) => ({ id: `sc-${s.id}`, get label() { return s.label; }, get desc() { return s.desc; }, get keywords() { return `${tr('快捷键 热键')} ${s.keywords}`; } })),
    },
    {
        id: 'permissions',
        get title() {
            return tr('权限');
        },
        icon: <Icon name="lock"/>, only: 'mac',
        items: [
            { id: 'perm-accessibility', get label() {
                    return tr('辅助功能');
                }, get desc() {
                    return tr('用于向本机注入键鼠事件');
                }, get keywords() { return tr('权限 鼠标 隐私'); } },
            { id: 'perm-input', get label() {
                    return tr('输入监控');
                }, get desc() {
                    return tr('用于控制其它设备');
                }, get keywords() { return tr('权限 键盘 隐私'); } },
            { id: 'perm-network', get label() {
                    return tr('本地网络');
                }, get desc() {
                    return tr('用于发现和连接局域网设备');
                }, get keywords() { return tr('权限 网络 局域网 隐私'); } },
            { id: 'microphonePermission', get label() { return tr('麦克风'); }, get desc() { return tr('将本机麦克风共享给其他设备；仅在使用时采集'); } },
            { id: 'perm-audio', get label() {
                    return tr('系统音频录制');
                }, get desc() {
                    return tr('用于转发音频到其它设备');
                }, get keywords() { return tr('权限 声音 录音 隐私 音频录制 系统音频录制'); } },
        ],
    },
    {
        id: 'diagnostics',
        get title() {
            return tr('诊断');
        },
        icon: <PulseIcon />,
        items: [
            { id: 'logLevel', get label() {
                    return tr('日志级别');
                }, get desc() {
                    return tr('越详细，记下的信息越多，占用空间也越大');
                }, get keywords() { return tr('日志 log'); } },
            { id: 'logMaxMb', get label() {
                    return tr('日志总大小上限');
                }, get desc() {
                    return tr('超过后自动删除最旧的日志');
                }, get keywords() { return tr('日志 天 清理'); } },
        ],
    },
];
export const sectionsFor = (p: Platform, shortcuts = SHORTCUTS): SectionMeta[] => SECTIONS.filter((s) => !s.only || s.only === p)
    .map((s) => ({ ...s, items: (s.id === 'shortcuts' ? shortcuts.filter(row=>!row.only || row.only===p).map(row=>({id:`sc-${row.id}`,label:row.label,desc:row.desc,keywords:`${tr('快捷键 热键')} ${row.keywords}`})) : s.items).filter((i: ItemMeta) => !i.only || i.only === p) }));
const norm = (s: string) => s.toLowerCase().replace(/\s+/g, '');
export function searchSections(p: Platform, query: string, shortcuts = SHORTCUTS): Map<SectionId, Set<string> | 'all'> {
    const q = norm(query);
    const out = new Map<SectionId, Set<string> | 'all'>();
    for (const s of sectionsFor(p, shortcuts)) {
        if (!q) {
            out.set(s.id, 'all');
            continue;
        }
        if (norm(s.title).includes(q)) {
            out.set(s.id, 'all');
            continue;
        }
        const hit = s.items.filter((i) => [text(i.label, p), text(i.desc, p), i.keywords ?? ''].some((t) => norm(t).includes(q)));
        if (hit.length) {
            const matches = new Set(hit.map((i) => i.id));
            // Keep dependent controls usable when search finds only a child.
            for (const item of hit) if (item.parent) matches.add(item.parent);
            for (const item of s.items) if (item.parent && matches.has(item.parent)) matches.add(item.id);
            out.set(s.id, matches);
        }
    }
    return out;
}
