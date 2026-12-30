import './styles.css';
import {
    api, apiUrl, esc, fmtBytes, fmtTime, fmtUptime,
    setCsrfToken, setSafePrefix, showModal, toast, wsUrl,
} from './api';
import { gaugeHtml, renderLineChart } from './charts';

interface NavItem {
    id: string;
    path: string;
    label: string;
    icon: string;
}

const ICONS = {
    home: '<path d="M2 7.5L8 2.5l6 5"/><path d="M3.5 6.8V13.5h9V6.8"/>',
    sites: '<circle cx="8" cy="8" r="6"/><path d="M2 8h12M8 2a9 9 0 0 1 0 12M8 2a9 9 0 0 0 0 12"/>',
    monitor: '<path d="M2 12.5h12"/><path d="M3 9.5l3-3.5 2.5 2.5 4.5-5"/>',
    firewall: '<path d="M8 1.8l5 2v4c0 3.2-2.1 5.4-5 6.4-2.9-1-5-3.2-5-6.4v-4l5-2z"/>',
    files: '<path d="M2 4.5a1 1 0 0 1 1-1h3.2l1.3 1.5H13a1 1 0 0 1 1 1v6a1 1 0 0 1-1 1H3a1 1 0 0 1-1-1z"/>',
    terminal: '<rect x="1.5" y="2.5" width="13" height="11" rx="1.5"/><path d="M4.5 6l2.2 2-2.2 2M8.2 10h3.1"/>',
    logs: '<rect x="2.5" y="2" width="11" height="12" rx="1"/><path d="M5 5.5h6M5 8h6M5 10.5h4"/>',
    crontab: '<rect x="2" y="3" width="12" height="11" rx="1"/><path d="M2 6.5h12M5.5 1.8v2.4M10.5 1.8v2.4"/>',
    software: '<rect x="2" y="2" width="5" height="5" rx=".8"/><rect x="9" y="2" width="5" height="5" rx=".8"/><rect x="2" y="9" width="5" height="5" rx=".8"/><rect x="9" y="9" width="5" height="5" rx=".8"/>',
    settings: '<circle cx="8" cy="8" r="2.2"/><path d="M8 1.8v1.8M8 12.4v1.8M1.8 8h1.8M12.4 8h1.8M3.6 3.6l1.3 1.3M11.1 11.1l1.3 1.3M12.4 3.6l-1.3 1.3M4.9 11.1l-1.3 1.3"/>',
    logout: '<path d="M6 2.5H3a1 1 0 0 0-1 1v9a1 1 0 0 0 1 1h3"/><path d="M10.5 5L13.5 8l-3 3M6 8h7.5"/>',
};

const NAV: NavItem[] = [
    { id: 'home', path: '/', label: '首页', icon: ICONS.home },
    { id: 'sites', path: '/sites', label: '网站', icon: ICONS.sites },
    { id: 'monitor', path: '/monitor', label: '监控', icon: ICONS.monitor },
    { id: 'firewall', path: '/firewall', label: '安全', icon: ICONS.firewall },
    { id: 'files', path: '/files', label: '文件', icon: ICONS.files },
    { id: 'terminal', path: '/terminal', label: '终端', icon: ICONS.terminal },
    { id: 'logs', path: '/logs', label: '日志', icon: ICONS.logs },
    { id: 'crontab', path: '/crontab', label: '计划任务', icon: ICONS.crontab },
    { id: 'software', path: '/software', label: '软件管理', icon: ICONS.software },
    { id: 'settings', path: '/settings', label: '面板设置', icon: ICONS.settings },
];

let cleanupFn: (() => void) | null = null;
let appTitle = 'edgepanel';
let currentHost = '';
let currentIp = '';
let editorLoading: Promise<void> | null = null;
let termLoading: Promise<void> | null = null;

function loadAsset(kind: 'editor' | 'terminal'): Promise<void> {
    const check = kind === 'editor' ? '__EP_MOUNT_MONACO__' : '__EP_MOUNT_TERM__';
    if (typeof (window as any)[check] === 'function') return Promise.resolve();
    const existing = kind === 'editor' ? editorLoading : termLoading;
    if (existing) return existing;

    const ver = (window as any).__EP_VER__ || '';
    const prefix = (window as any).__EP_PREFIX__ || '';
    const cssId = `ep-css-${kind}`;
    if (!document.getElementById(cssId)) {
        const link = document.createElement('link');
        link.id = cssId;
        link.rel = 'stylesheet';
        link.href = `${prefix}/assets/${kind}.css?v=${ver}`;
        document.head.appendChild(link);
    }
    const p = new Promise<void>((resolve, reject) => {
        const s = document.createElement('script');
        s.src = `${prefix}/assets/${kind}.js?v=${ver}`;
        s.onload = () => (typeof (window as any)[check] === 'function' ? resolve() : reject(new Error(`${kind} 初始化失败`)));
        s.onerror = () => reject(new Error(`${kind} 加载失败`));
        document.head.appendChild(s);
    });
    if (kind === 'editor') editorLoading = p;
    else termLoading = p;
    return p;
}

function currentRoute(): { page: string; query: URLSearchParams } {
    const prefix = (window as any).__EP_PREFIX__ || '';
    let p = window.location.pathname;
    if (prefix && p.startsWith(prefix)) p = p.slice(prefix.length) || '/';
    const clean = p.replace(/\/+$/, '') || '/';
    const map: Record<string, string> = {
        '/': 'home',
        '/sites': 'sites',
        '/monitor': 'monitor',
        '/firewall': 'firewall',
        '/files': 'files',
        '/terminal': 'terminal',
        '/logs': 'logs',
        '/crontab': 'crontab',
        '/software': 'software',
        '/settings': 'settings',
    };
    return { page: map[clean] || 'home', query: new URLSearchParams(window.location.search) };
}

function navigate(path: string) {
    const prefix = (window as any).__EP_PREFIX__ || '';
    window.history.pushState({}, '', prefix + path);
    renderApp();
}

function openMonacoFile(path: string, onSaved?: () => void) {
    api('/files/body', { query: { path } }).then(async res => {
        if (!res.status || !res.data) {
            toast(res.msg || '读取文件失败', 'err');
            return;
        }
        try {
            await loadAsset('editor');
        } catch (e: any) {
            toast(e?.message || '编辑器加载失败', 'err');
            return;
        }
        let handle: any = null;
        let encoding = res.data.encoding || 'utf-8';
        const hasBom = !!res.data.has_bom;
        let savedVer = 0;
        let autoTimer: number | null = null;
        let allowClose = false;

        const wrap = document.createElement('div');
        wrap.style.cssText = 'display:flex;flex-direction:column;flex:1;min-height:0;gap:8px';
        wrap.innerHTML = `<div style="display:flex;justify-content:space-between;align-items:center;gap:8px;flex-wrap:wrap">
            <small class="muted">Ctrl+S 保存　Ctrl+F 查找　Ctrl+H 替换 <span id="ep-ed-auto-state" style="color:#20a53a;margin-left:8px"></span></small>
            <select class="select" id="ep-ed-enc" style="width:92px">
                ${['utf-8', 'GBK', 'GB2312', 'BIG5'].map(c => `<option value="${c}" ${c === encoding ? 'selected' : ''}>${c}</option>`).join('')}
            </select>
        </div>
        <div class="editor-container" id="ep-ed-host"></div>`;

        const isDirty = () => !!handle && (handle.isDirty(savedVer) || (wrap.querySelector('#ep-ed-enc') as HTMLSelectElement).value !== encoding);
        const onBeforeUnload = (e: BeforeUnloadEvent) => {
            if (isDirty()) { e.preventDefault(); e.returnValue = ''; }
        };
        window.addEventListener('beforeunload', onBeforeUnload);

        const doSave = async () => {
            if (!handle) return;
            const codec = (wrap.querySelector('#ep-ed-enc') as HTMLSelectElement).value;
            const r = await api('/files/save', {
                method: 'POST',
                body: { path, data: handle.getValue(), encoding: codec, has_bom: hasBom },
            });
            if (r.status) {
                savedVer = handle.versionId();
                encoding = codec;
                toast('文件保存成功', 'ok');
                onSaved?.();
            } else {
                toast(r.msg || '保存失败', 'err');
            }
        };

        const doRefresh = async (silent = false) => {
            if (!handle) return;
            if (silent && (document.hidden || isDirty())) return;
            if (!silent && isDirty() && !confirm('文件有未保存修改，确定放弃并刷新？')) return;
            const r = await api('/files/body', { query: { path } });
            if (r.status && r.data && handle) {
                if (!silent || r.data.data !== handle.getValue()) {
                    handle.setValue(r.data.data);
                    encoding = r.data.encoding || 'utf-8';
                    (wrap.querySelector('#ep-ed-enc') as HTMLSelectElement).value = encoding;
                    savedVer = handle.versionId();
                    if (silent) handle.revealEnd();
                }
                if (!silent) toast('已刷新', 'ok');
            }
        };

        showModal({
            title: `在线编辑 [${path}]`,
            body: wrap,
            bodyClass: 'editor-body',
            wide: true,
            buttons: [
                {
                    label: '自动刷新',
                    onClick: () => {
                        const st = wrap.querySelector('#ep-ed-auto-state')!;
                        if (autoTimer) {
                            clearInterval(autoTimer);
                            autoTimer = null;
                            st.textContent = '';
                            toast('已关闭自动刷新');
                        } else {
                            autoTimer = window.setInterval(() => doRefresh(true), 3000);
                            st.textContent = '● 自动刷新中（编辑时暂停）';
                            toast('已开启自动刷新（3s）');
                        }
                    },
                },
                { label: '刷新', onClick: () => doRefresh(false) },
                { label: '保存', cls: 'btn-success', onClick: () => doSave() },
                {
                    label: '关闭',
                    onClick: close => {
                        if (!allowClose && isDirty() && !confirm('文件尚未保存，确定放弃修改并关闭？')) return;
                        allowClose = true;
                        close();
                    },
                },
            ],
            onMount: () => {
                handle = (window as any).__EP_MOUNT_MONACO__({
                    container: wrap.querySelector('#ep-ed-host')!,
                    value: res.data.data,
                    path,
                    onSave: doSave,
                });
                savedVer = handle.versionId();
            },
            onClose: () => {
                if (autoTimer) clearInterval(autoTimer);
                window.removeEventListener('beforeunload', onBeforeUnload);
                handle?.dispose();
                handle = null;
            },
        });
    });
}

function renderLogin() {
    document.title = appTitle;
    const root = document.getElementById('root')!;
    let sliderState: { id: string; target_x: number; track_width: number } | null = null;
    let sliderX = 0;

    root.innerHTML = `<div class="login-page">
        <form class="login-card" id="ep-login-form">
            <img class="login-logo" src="${apiUrl('/assets/favicon.svg')}" alt="">
            <h1 class="login-title">${esc(appTitle)}</h1>
            <div class="login-field"><input class="input" name="username" placeholder="账号" autocomplete="username" required></div>
            <div class="login-field"><input class="input" name="password" type="password" placeholder="密码" autocomplete="current-password" required></div>
            <div id="ep-slider-slot"></div>
            <button class="btn btn-success login-btn" type="submit">登录</button>
            <div class="login-err" id="ep-login-err"></div>
        </form>
    </div>`;

    const drawSlider = (s: { id: string; target_x: number; track_width: number }) => {
        sliderState = s;
        sliderX = 0;
        const slot = document.getElementById('ep-slider-slot')!;
        slot.innerHTML = `<div class="slider-wrap">
            <div class="slider-track" id="ep-track" style="width:100%">
                <div class="slider-target" style="left:${s.target_x}px"></div>
                <div class="slider-thumb" id="ep-thumb">»</div>
            </div>
            <div class="slider-hint">请拖动滑块对齐绿色框（2 分钟内有效）</div>
        </div>`;
        const track = document.getElementById('ep-track')!;
        const thumb = document.getElementById('ep-thumb')!;
        const max = () => Math.max(0, track.clientWidth - 36);
        let dragging = false;
        let startX = 0;
        thumb.onpointerdown = e => {
            dragging = true;
            startX = e.clientX - sliderX;
            thumb.setPointerCapture(e.pointerId);
        };
        thumb.onpointermove = e => {
            if (!dragging) return;
            sliderX = Math.max(0, Math.min(max(), Math.round(e.clientX - startX)));
            thumb.style.left = sliderX + 'px';
        };
        thumb.onpointerup = () => { dragging = false; };
    };

    const form = document.getElementById('ep-login-form') as HTMLFormElement;
    const errEl = document.getElementById('ep-login-err')!;
    form.onsubmit = async e => {
        e.preventDefault();
        errEl.textContent = '';
        const fd = new FormData(form);
        const body: any = {
            username: String(fd.get('username') || ''),
            password: String(fd.get('password') || ''),
        };
        if (sliderState) {
            body.slider_id = sliderState.id;
            body.slider_x = sliderX;
        }
        const res = await api<any>('/auth/login', { method: 'POST', body });
        if (res.status) {
            if (res.data?.csrf_token) setCsrfToken(res.data.csrf_token);
            toast('登录成功');
            renderApp();
            return;
        }
        errEl.textContent = res.msg || '登录失败';
        if ((res as any).slider) {
            drawSlider((res as any).slider);
        }
    };
}

function renderShell(active: string, bodyHtml: string) {
    const root = document.getElementById('root')!;
    root.innerHTML = `<div class="ep-shell">
        <aside class="sidebar-scroll">
            <h3 class="mypcip"><img class="brand-mark" src="${apiUrl('/assets/favicon.svg')}" alt=""><span id="ep-sidebar-ip">${esc(currentIp || currentHost || appTitle)}</span></h3>
            <ul class="menu">
                ${NAV.map(n => `<li class="${n.id === active ? 'active' : ''}">
                    <a data-nav="${n.path}"><svg viewBox="0 0 16 16">${n.icon}</svg><span>${n.label}</span></a>
                </li>`).join('')}
                <li><a id="ep-logout"><svg viewBox="0 0 16 16">${ICONS.logout}</svg><span>退出</span></a></li>
            </ul>
            <div class="sidebar-panels" id="ep-panels"></div>
            <div class="btpc-plus" id="ep-panel-add" title="添加侧边栏页面 / 关联面板">+</div>
        </aside>
        <div class="main-content">
            <div class="page-body" id="ep-page">${bodyHtml}</div>
            <footer class="footer">${esc(appTitle)} · Rust Unified Edition</footer>
        </div>
    </div>`;

    root.querySelectorAll<HTMLAnchorElement>('[data-nav]').forEach(a => {
        a.onclick = e => {
            e.preventDefault();
            navigate(a.dataset.nav || '/');
        };
    });
    document.getElementById('ep-logout')?.addEventListener('click', async () => {
        await api('/auth/logout', { method: 'POST' });
        renderLogin();
    });

    const loadPanels = async () => {
        const box = document.getElementById('ep-panels');
        if (!box) return;
        const r = await api<any[]>('/panels');
        const list = r.data || [];
        box.innerHTML = list.map(p => `<div class="mypcipnew" data-pid="${p.id}" data-url="${esc(p.url)}" title="${esc(p.url)}">
            <span class="pl-title">${esc(p.title)}</span>
            <span class="pl-edit" data-pedit="${p.id}" title="编辑">✎</span>
        </div>`).join('');
        box.querySelectorAll<HTMLElement>('.mypcipnew').forEach(el => {
            el.onclick = (e: MouseEvent) => {
                if ((e.target as HTMLElement).closest('.pl-edit')) return;
                const url = el.dataset.url || '';
                const id = Number(el.dataset.pid);
                api(`/panels/${id}/click`, { method: 'POST' });
                if (url.startsWith('/')) navigate(url);
                else window.open(url, '_blank', 'noopener');
            };
        });
        box.querySelectorAll<HTMLElement>('[data-pedit]').forEach(btn => {
            btn.onclick = (e: MouseEvent) => {
                e.stopPropagation();
                const item = list.find(x => x.id === Number(btn.dataset.pedit));
                if (item) openPanelModal(item);
            };
        });
    };

    const openPanelModal = (item?: any) => {
        const isEdit = !!item;
        const buttons: any[] = [
            {
                label: isEdit ? '保存' : '添加',
                cls: 'btn-success',
                onClick: async (close: () => void, m: HTMLElement) => {
                    const payload = {
                        title: (m.querySelector('#pm-title') as HTMLInputElement).value.trim(),
                        url: (m.querySelector('#pm-url') as HTMLInputElement).value.trim(),
                        username: (m.querySelector('#pm-user') as HTMLInputElement).value.trim(),
                        password: (m.querySelector('#pm-pass') as HTMLInputElement).value,
                    };
                    const rr = await api(isEdit ? `/panels/${item.id}` : '/panels', { method: 'POST', body: payload });
                    toast(rr.msg, rr.status ? 'ok' : 'err');
                    if (rr.status) { close(); loadPanels(); }
                },
            },
        ];
        if (isEdit) {
            buttons.push({
                label: '删除',
                cls: 'btn-danger',
                onClick: async (close: () => void) => {
                    if (!confirm(`确定移除「${item.title}」？`)) return;
                    const rr = await api(`/panels/${item.id}`, { method: 'DELETE' });
                    toast(rr.msg, rr.status ? 'ok' : 'err');
                    if (rr.status) { close(); loadPanels(); }
                },
            });
        }
        buttons.push({ label: '取消', onClick: (c: () => void) => c() });
        showModal({
            title: isEdit ? `编辑侧边栏页面 [${item.title}]` : '添加侧边栏页面 / 关联面板',
            body: `<div class="form-row"><label>显示名称</label><div class="field"><input class="input" id="pm-title" placeholder="如：路由器 / 监控 / 其他面板" value="${esc(item?.title || '')}"></div></div>
                   <div class="form-row"><label>页面地址</label><div class="field"><input class="input" id="pm-url" placeholder="http://192.168.0.1 或 /files" value="${esc(item?.url || '')}"></div></div>
                   <div class="form-row"><label>备注账号</label><div class="field"><input class="input" id="pm-user" placeholder="可选" value="${esc(item?.username || '')}"></div></div>
                   <div class="form-row"><label>备注密码</label><div class="field"><input class="input" id="pm-pass" type="password" placeholder="可选" value="${esc(item?.password || '')}"></div></div>`,
            buttons,
        });
    };

    document.getElementById('ep-panel-add')?.addEventListener('click', () => openPanelModal());
    loadPanels();
}

// ---------------- Views ----------------

function viewHome(host: HTMLElement): () => void {
    let curIface = localStorage.getItem('ep_home_iface') || '';
    let curDisk = localStorage.getItem('ep_home_disk') || '';
    let chartTab: 'net' | 'disk' = 'net';
    let ws: WebSocket | null = null;
    let lastSys: any = null;

    host.innerHTML = `
        <div class="index-pos-box" style="margin:-15px -15px 15px">
            <div id="ep-sys-info">系统: 读取中…</div>
            <div style="display:flex;gap:12px;align-items:center">
                <span id="ep-ver" class="muted"></span>
                <a class="btlink" id="ep-freemem">释放内存</a>
                <a class="btlink" id="ep-reboot">重启</a>
            </div>
        </div>
        <div id="ep-danger-box"></div>
        <div class="card"><div class="card-title">状态</div><div class="gauge-row" id="ep-gauges"></div></div>
        <div class="card"><div class="card-title">概览</div><div class="overview-grid" id="ep-overview"></div></div>
        <div class="grid-2">
            <div class="card">
                <div class="card-title"><span>常用服务</span><a class="btlink" id="ep-svc-more" style="font-size:12px">全部服务</a></div>
                <div class="card-body table-wrap" id="ep-home-svc" style="min-height:290px"><span class="muted">加载中…</span></div>
            </div>
            <div class="card">
                <div class="card-title">
                    <div class="tabs" style="margin:0;border:none">
                        <button class="tab-btn active" id="ep-tab-net" style="padding:4px 12px">流量</button>
                        <button class="tab-btn" id="ep-tab-disk" style="padding:4px 12px">磁盘IO</button>
                    </div>
                    <div style="display:flex;gap:6px;align-items:center">
                        <select class="select" id="ep-iface-sel" style="height:24px;font-size:12px;padding:0 6px"><option value="">自动</option></select>
                        <select class="select" id="ep-disk-sel" style="height:24px;font-size:12px;padding:0 6px;display:none"><option value="ALL">全部</option></select>
                    </div>
                </div>
                <div class="card-body">
                    <div id="ep-pane-net">
                        <div class="chart-stats" id="ep-net-stats"></div>
                        <div class="chart-box" id="ep-net-chart" style="height:220px"></div>
                    </div>
                    <div id="ep-pane-disk" style="display:none">
                        <div class="chart-stats" id="ep-disk-stats"></div>
                        <div class="chart-box" id="ep-disk-chart" style="height:220px"></div>
                    </div>
                </div>
            </div>
        </div>`;

    const doReleaseMem = async () => {
        const r = await api('/system/release_memory', { method: 'POST' });
        if (r.status && r.data) toast(`已释放缓存 ${fmtBytes(r.data.freed)}`, 'ok');
        else toast(r.msg, r.status ? 'ok' : 'err');
    };

    document.getElementById('ep-svc-more')!.onclick = () => navigate('/monitor');
    document.getElementById('ep-freemem')!.onclick = doReleaseMem;
    document.getElementById('ep-reboot')!.onclick = () => {
        if (!confirm('确认重启设备？')) return;
        api('/power/reboot', { method: 'POST' }).then(r => toast(r.msg, r.status ? 'warn' : 'err'));
    };

    const upHist: number[] = [];
    const downHist: number[] = [];
    const readHist: number[] = [];
    const writeHist: number[] = [];
    const timeHist: string[] = [];

    const drawCharts = () => {
        if (chartTab === 'net') {
            const nc = document.getElementById('ep-net-chart');
            if (nc) renderLineChart(nc, [{ name: '上行', color: '#20a53a', data: upHist }, { name: '下行', color: '#1890ff', data: downHist }], v => fmtBytes(v) + '/s', { labels: timeHist });
        } else {
            const dc = document.getElementById('ep-disk-chart');
            if (dc) renderLineChart(dc, [{ name: '读取', color: '#e6a23c', data: readHist }, { name: '写入', color: '#20a53a', data: writeHist }], v => fmtBytes(v) + '/s', { labels: timeHist });
        }
    };

    const switchTab = (tab: 'net' | 'disk') => {
        chartTab = tab;
        document.getElementById('ep-tab-net')!.classList.toggle('active', tab === 'net');
        document.getElementById('ep-tab-disk')!.classList.toggle('active', tab === 'disk');
        document.getElementById('ep-pane-net')!.style.display = tab === 'net' ? '' : 'none';
        document.getElementById('ep-pane-disk')!.style.display = tab === 'disk' ? '' : 'none';
        document.getElementById('ep-iface-sel')!.style.display = tab === 'net' ? '' : 'none';
        document.getElementById('ep-disk-sel')!.style.display = tab === 'disk' ? '' : 'none';
        drawCharts();
    };
    document.getElementById('ep-tab-net')!.onclick = () => switchTab('net');
    document.getElementById('ep-tab-disk')!.onclick = () => switchTab('disk');

    const loadState = (pct: number): [string, string] => {
        if (pct <= 30) return ['运行流畅', '#20a53a'];
        if (pct <= 70) return ['运行正常', '#6ea520'];
        if (pct <= 90) return ['运行缓慢', '#ff9900'];
        return ['运行堵塞', '#dd2f00'];
    };

    const update = (sys: any) => {
        lastSys = sys;
        currentHost = sys.host;
        currentIp = sys.ip || sys.host;
        const ipEl = document.getElementById('ep-sidebar-ip');
        if (ipEl) ipEl.textContent = currentIp;

        const info = document.getElementById('ep-sys-info');
        if (info) {
            const temp = sys.temperature !== null ? ` · ${sys.temperature}°C` : '';
            info.textContent = `系统: ${sys.os} (${sys.arch})　运行: ${fmtUptime(sys.uptime)}${temp}`;
        }

        // Danger alerts (matches original #messageError)
        const alerts: string[] = [];
        const memAvail = Math.max(0, (sys.memory[1] || 0) - (sys.memory[0] || 0));
        if (sys.memory[1] > 0 && memAvail < 64 * 1024 * 1024) {
            alerts.push(`当前可用内存仅 ${fmtBytes(memAvail)} (<64MB)，建议释放内存。`);
        }
        const mounts: any[] = sys.mounts || [];
        for (const m of mounts) {
            if ((m.mount === '/' || m.mount === '/www') && m.avail > 0 && m.avail < 1024 * 1024 * 1024) {
                alerts.push(`分区 [${m.mount}] 可用空间不足 1GB（剩余 ${fmtBytes(m.avail)}）。`);
            }
            if (m.inode_pct >= 95) {
                alerts.push(`分区 [${m.mount}] Inode 使用率达到 ${m.inode_pct}%，请及时清理小文件！`);
            }
        }
        const db = document.getElementById('ep-danger-box');
        if (db) {
            db.innerHTML = alerts.length
                ? `<div class="danger-banner">${alerts.map(a => `<div>⚠ ${esc(a)}</div>`).join('')}</div>`
                : '';
        }

        const memPct = sys.memory[1] ? (sys.memory[0] / sys.memory[1]) * 100 : 0;
        const loadPct = Math.min(100, (sys.load[0] / Math.max(1, sys.cores)) * 100);
        const [loadText, loadColor] = loadState(loadPct);
        const coreLines = (sys.cpu_per_core || []).map((v: number, i: number) => `CPU-${i + 1}: ${v.toFixed(1)}%`).join(' | ');
        const cpuTip = `${sys.cpu_model ? sys.cpu_model + '\n' : ''}${sys.cores} 核心${coreLines ? '\n' + coreLines : ''}`;
        const loadTip = `1 分钟负载: ${sys.load[0].toFixed(2)}\n5 分钟负载: ${sys.load[1].toFixed(2)}\n15 分钟负载: ${sys.load[2].toFixed(2)}`;

        const gauges = document.getElementById('ep-gauges');
        if (gauges) {
            const diskGauges = mounts.length
                ? mounts.map(m => {
                    const dp = m.total ? (m.used / m.total) * 100 : 0;
                    const iTip = m.inodes_total ? `类型: ${m.fs_type}\n可用: ${fmtBytes(m.avail)}\nInode: ${m.inodes_used} / ${m.inodes_total} (${m.inode_pct}%)` : `类型: ${m.fs_type}`;
                    return gaugeHtml(m.mount, dp, `${fmtBytes(m.used)} / ${fmtBytes(m.total)}`, { title: iTip, sub2: m.fs_type });
                }).join('')
                : gaugeHtml('根分区', sys.disk[1] ? (sys.disk[0] / sys.disk[1]) * 100 : 0, `${fmtBytes(sys.disk[0])} / ${fmtBytes(sys.disk[1])}`);
            gauges.innerHTML =
                gaugeHtml('负载状态', loadPct, `${sys.load[0].toFixed(2)} / ${sys.load[1].toFixed(2)} / ${sys.load[2].toFixed(2)}`, { title: loadTip, sub2: loadText, color: loadColor }) +
                gaugeHtml('CPU 使用率', sys.cpu ?? 0, `${sys.cores} 核心`, { title: cpuTip }) +
                `<div id="ep-mem-gauge">${gaugeHtml('内存使用率', memPct, `${fmtBytes(sys.memory[0])} / ${fmtBytes(sys.memory[1])}`, { title: '点击释放内存缓存\nSwap: ' + fmtBytes(sys.swap[0]) + ' / ' + fmtBytes(sys.swap[1]), sub2: '点击释放内存', clickable: true })}</div>` +
                diskGauges;
            document.getElementById('ep-mem-gauge')?.addEventListener('click', doReleaseMem);
        }

        const ts = new Date((sys.timestamp || Date.now() / 1000) * 1000);
        const lbl = `${String(ts.getHours()).padStart(2, '0')}:${String(ts.getMinutes()).padStart(2, '0')}:${String(ts.getSeconds()).padStart(2, '0')}`;
        if (sys.up !== null && sys.down !== null) {
            upHist.push(sys.up);
            downHist.push(sys.down);
            readHist.push(sys.disk_read_bps ?? 0);
            writeHist.push(sys.disk_write_bps ?? 0);
            timeHist.push(lbl);
            if (upHist.length > 40) {
                upHist.shift(); downHist.shift(); readHist.shift(); writeHist.shift(); timeHist.shift();
            }
        }
        const ns = document.getElementById('ep-net-stats');
        if (ns) {
            ns.innerHTML = `
                <div><div class="lbl">上行</div><div class="num">${fmtBytes(sys.up)}/s</div></div>
                <div><div class="lbl">下行</div><div class="num">${fmtBytes(sys.down)}/s</div></div>
                <div><div class="lbl">总发送</div><div class="num">${fmtBytes(sys.total_up)}</div></div>
                <div><div class="lbl">总接收</div><div class="num">${fmtBytes(sys.total_down)}</div></div>`;
        }
        const ds = document.getElementById('ep-disk-stats');
        if (ds) {
            ds.innerHTML = `
                <div><div class="lbl">读取</div><div class="num">${fmtBytes(sys.disk_read_bps)}/s</div></div>
                <div><div class="lbl">写入</div><div class="num">${fmtBytes(sys.disk_write_bps)}/s</div></div>
                <div><div class="lbl">每秒读写</div><div class="num">${sys.disk_iops ?? 0} IOPS</div></div>
                <div><div class="lbl">IO 延迟</div><div class="num">${sys.disk_time_ms ?? 0} ms</div></div>`;
        }
        drawCharts();
    };

    const connectWs = () => {
        ws?.close();
        const q: Record<string, string> = {};
        if (curIface) q.iface = curIface;
        if (curDisk) q.disk = curDisk;
        ws = new WebSocket(wsUrl('metrics', q));
        ws.onmessage = ev => {
            try { update(JSON.parse(ev.data)); } catch {}
        };
    };

    const ifaceSel = document.getElementById('ep-iface-sel') as HTMLSelectElement;
    ifaceSel.onchange = () => {
        curIface = ifaceSel.value;
        localStorage.setItem('ep_home_iface', curIface);
        upHist.length = 0; downHist.length = 0; timeHist.length = 0;
        connectWs();
    };
    const diskSel = document.getElementById('ep-disk-sel') as HTMLSelectElement;
    diskSel.onchange = () => {
        curDisk = diskSel.value;
        localStorage.setItem('ep_home_disk', curDisk);
        readHist.length = 0; writeHist.length = 0;
        connectWs();
    };

    const loadHomeSvc = async () => {
        const res = await api<any[]>('/services');
        const box = document.getElementById('ep-home-svc');
        if (!box) return;
        const keyUnits = (res.data || []).filter(u =>
            /^(edgepanel|ssh|cron|systemd-journald|NetworkManager|wpa_supplicant|nginx|docker|ufw)\b/i.test(u.unit)
        ).slice(0, 8);
        if (!keyUnits.length) {
            box.innerHTML = `<span class="muted">暂无可展示服务</span>`;
            return;
        }
        box.innerHTML = `<table class="ep-table"><thead><tr><th>服务</th><th>状态</th><th>操作</th></tr></thead><tbody>` +
            keyUnits.map(u => `<tr>
                <td><strong>${esc(u.unit)}</strong></td>
                <td><span class="badge ${u.active === 'active' ? 'badge-ok' : 'badge-warn'}">${esc(u.active)}</span></td>
                <td style="white-space:nowrap">
                    <a class="btlink" data-hsvc="${esc(u.unit)}" data-act="restart">重启</a> ·
                    <a class="btlink" data-hsvc="${esc(u.unit)}" data-act="${u.active === 'active' ? 'stop' : 'start'}">${u.active === 'active' ? '停止' : '启动'}</a>
                </td>
            </tr>`).join('') + `</tbody></table>`;
        box.querySelectorAll<HTMLElement>('[data-hsvc]').forEach(a => {
            a.onclick = async () => {
                const rr = await api('/services/control', { method: 'POST', body: { unit: a.dataset.hsvc, action: a.dataset.act } });
                toast(rr.msg, rr.status ? 'ok' : 'err');
                loadHomeSvc();
            };
        });
    };

    api('/dashboard', { query: { ...(curIface ? { iface: curIface } : {}), ...(curDisk ? { disk: curDisk } : {}) } }).then(res => {
        if (!res.status || !res.data) return;
        const ver = document.getElementById('ep-ver');
        if (ver) ver.textContent = `v${res.data.version}`;
        const ifaces: string[] = res.data.ifaces || [];
        if (ifaces.length) {
            ifaceSel.innerHTML = `<option value="">自动 (${esc(res.data.system.iface || '')})</option>` +
                ifaces.map(i => `<option value="${esc(i)}" ${i === curIface ? 'selected' : ''}>${esc(i)}</option>`).join('');
        }
        const disks: string[] = res.data.disks || [];
        if (disks.length) {
            diskSel.innerHTML = `<option value="ALL">全部磁盘</option>` +
                disks.map(d => `<option value="${esc(d)}" ${d === curDisk ? 'selected' : ''}>${esc(d)}</option>`).join('');
        }
        const ov = document.getElementById('ep-overview');
        if (ov) {
            const c = res.data.counts;
            ov.innerHTML = `
                <div class="overview-item"><p>网站</p><div class="val" data-go="/sites">${c.sites}</div></div>
                <div class="overview-item"><p>计划任务</p><div class="val" data-go="/crontab">${c.crons}</div></div>
                <div class="overview-item"><p>防火墙规则</p><div class="val" data-go="/firewall">${c.firewall}</div></div>
                <div class="overview-item"><p>备份</p><div class="val" data-go="/settings">${c.backups}</div></div>`;
            ov.querySelectorAll<HTMLElement>('[data-go]').forEach(el => {
                el.onclick = () => navigate(el.dataset.go!);
            });
        }
        update(res.data.system);
    });

    loadHomeSvc();
    connectWs();
    void lastSys;
    return () => ws?.close();
}

function viewFiles(host: HTMLElement): () => void {
    let cwd = localStorage.getItem('ep_files_cwd') || '/';
    let search = '';
    let recursive = false;
    let viewMode: 'list' | 'grid' = (localStorage.getItem('ep_files_view') as any) === 'grid' ? 'grid' : 'list';
    const selected = new Set<string>();
    let clipboard: { mode: 'copy' | 'move'; paths: string[] } | null = null;
    try {
        const raw = sessionStorage.getItem('ep_files_clip');
        if (raw) clipboard = JSON.parse(raw);
    } catch {}
    const saveClip = (c: typeof clipboard) => {
        clipboard = c;
        if (c) sessionStorage.setItem('ep_files_clip', JSON.stringify(c));
        else sessionStorage.removeItem('ep_files_clip');
    };

    const isImg = (name: string) => /\.(png|jpe?g|gif|webp|bmp|ico|svg)$/i.test(name);
    const isArc = (name: string) => /\.(zip|tar\.gz|tgz|tar)$/i.test(name);

    host.innerHTML = `<div class="card">
        <div class="card-title"><span>文件管理</span><span class="muted" id="f-stat" style="font-size:12px"></span></div>
        <div class="card-body">
            <div class="toolbar">
                <div class="toolbar-group">
                    <button class="btn" id="f-up">上级</button>
                    <button class="btn" id="f-refresh">刷新</button>
                    <div class="crumb" id="f-crumb"></div>
                    <input class="input" id="f-path-input" style="width:180px" placeholder="路径回车跳转">
                </div>
                <div class="toolbar-group">
                    <input class="input" id="f-search" placeholder="搜索文件名" style="width:130px">
                    <label style="display:flex;align-items:center;gap:3px;color:#666;cursor:pointer"><input type="checkbox" id="f-rec">含子目录</label>
                    <button class="btn" id="f-view">${viewMode === 'grid' ? '列表' : '图标'}</button>
                </div>
            </div>
            <div class="toolbar">
                <div class="toolbar-group">
                    <button class="btn btn-success" id="f-new-file">新建文件</button>
                    <button class="btn" id="f-new-dir">新建目录</button>
                    <button class="btn" id="f-upload">上传</button>
                    <button class="btn" id="f-remote-dl">远程下载</button>
                    <button class="btn" id="f-paste" style="display:none"></button>
                    <button class="btn" id="f-recycle">回收站</button>
                    <button class="btn" id="f-term" title="在当前目录打开终端">终端</button>
                </div>
                <div class="toolbar-group" id="f-batch" style="display:none">
                    <span class="muted" id="f-sel-cnt"></span>
                    <button class="btn btn-sm" id="b-copy">复制</button>
                    <button class="btn btn-sm" id="b-cut">剪切</button>
                    <button class="btn btn-sm" id="b-chmod">权限</button>
                    <button class="btn btn-sm" id="b-zip">压缩</button>
                    <button class="btn btn-sm btn-danger" id="b-del">删除</button>
                </div>
            </div>
            <input type="file" id="f-file-picker" multiple style="display:none">
            <div id="f-container"></div>
        </div>
    </div>`;

    const syncBatchBar = () => {
        const bar = document.getElementById('f-batch')!;
        bar.style.display = selected.size > 0 ? 'flex' : 'none';
        document.getElementById('f-sel-cnt')!.textContent = `已选 ${selected.size} 项`;
        const paste = document.getElementById('f-paste')!;
        if (clipboard && clipboard.paths.length > 0) {
            paste.style.display = '';
            paste.textContent = `粘贴 (${clipboard.paths.length})`;
        } else {
            paste.style.display = 'none';
        }
    };

    const previewImage = (path: string, name: string) => {
        showModal({
            title: `预览 [${name}]`,
            body: `<div style="text-align:center;padding:10px"><img src="${apiUrl('/api/v1/files/raw?path=' + encodeURIComponent(path))}" style="max-width:100%;max-height:70vh;border:1px solid #eee"></div>`,
            buttons: [{ label: '下载', onClick: () => window.open(apiUrl('/api/v1/files/download?path=' + encodeURIComponent(path))) }, { label: '关闭', onClick: c => c() }],
        });
    };

    const openPermModal = (paths: string[], curMode = '0644', curOwner = '') => {
        showModal({
            title: paths.length === 1 ? `权限与所有者 [${paths[0].split('/').pop()}]` : `批量修改权限 (${paths.length} 项)`,
            body: `<div class="form-row"><label>权限 (八进制)</label><div class="field"><input class="input" id="pm-mode" value="${esc(curMode)}"></div></div>
                   <div class="form-row"><label>所有者 (可选)</label><div class="field"><input class="input" id="pm-owner" value="${esc(curOwner)}" placeholder="如 root:root 或 www-data:www-data"></div></div>`,
            buttons: [
                {
                    label: '应用',
                    cls: 'btn-success',
                    onClick: async (close, m) => {
                        const mode = (m.querySelector('#pm-mode') as HTMLInputElement).value.trim();
                        const owner = (m.querySelector('#pm-owner') as HTMLInputElement).value.trim();
                        const r = await api('/files/batch', { method: 'POST', body: { action: 'chmod', paths, mode, owner } });
                        toast(r.msg, r.status ? 'ok' : 'err');
                        if (r.status) { close(); load(cwd); }
                    },
                },
                { label: '取消', onClick: c => c() },
            ],
        });
    };

    const load = async (dir: string) => {
        const res = await api('/files/list', { query: { path: dir, search, recursive } });
        if (!res.status || !res.data) {
            toast(res.msg || '加载失败', 'err');
            return;
        }
        cwd = res.data.path;
        selected.clear();
        localStorage.setItem('ep_files_cwd', cwd);
        (document.getElementById('f-path-input') as HTMLInputElement).value = cwd;
        const items = res.data.items as any[];
        document.getElementById('f-stat')!.textContent = `共 ${items.length} 项`;

        const parts = cwd.split('/').filter(Boolean);
        let acc = '';
        const crumb = document.getElementById('f-crumb')!;
        crumb.innerHTML = `<a data-p="/">/</a>` + parts.map(p => {
            acc += '/' + p;
            return `<span class="sep">/</span><a data-p="${esc(acc)}">${esc(p)}</a>`;
        }).join('');
        crumb.querySelectorAll<HTMLAnchorElement>('[data-p]').forEach(a => {
            a.onclick = () => load(a.dataset.p!);
        });

        const container = document.getElementById('f-container')!;
        if (!items.length) {
            container.innerHTML = `<div class="muted" style="text-align:center;padding:28px">目录为空</div>`;
            syncBatchBar();
            return;
        }

        if (viewMode === 'grid') {
            container.innerHTML = `<div class="file-grid">${items.map(it => `<div class="file-tile" data-open="${esc(it.path)}" data-dir="${it.is_dir ? '1' : '0'}" data-name="${esc(it.name)}" title="${esc(it.name)}">
                <input type="checkbox" class="f-chk" value="${esc(it.path)}">
                <div class="ico">${it.is_dir ? '📁' : isImg(it.name) ? '🖼️' : isArc(it.name) ? '📦' : '📄'}</div>
                <div class="nm">${esc(it.name)}</div>
            </div>`).join('')}</div>`;
        } else {
            container.innerHTML = `<div class="table-wrap"><table class="ep-table">
                <thead><tr><th style="width:28px"><input type="checkbox" id="f-all"></th><th>名称</th><th>权限 / 所有者</th><th>大小</th><th>修改时间</th><th>操作</th></tr></thead>
                <tbody id="f-tbody">${items.map(it => `<tr>
                    <td><input type="checkbox" class="f-chk" value="${esc(it.path)}"></td>
                    <td><a class="${it.is_dir ? 'btlink' : ''}" data-open="${esc(it.path)}" data-dir="${it.is_dir ? '1' : '0'}" data-name="${esc(it.name)}">${it.is_dir ? '📁' : isImg(it.name) ? '🖼️' : isArc(it.name) ? '📦' : '📄'} ${esc(recursive && search ? it.path : it.name)}</a></td>
                    <td><a class="btlink" data-chmod="${esc(it.path)}" data-mode="${esc(it.mode)}" data-owner="${esc(it.owner || '')}">${esc(it.mode)}</a> <span class="muted">${esc(it.owner || '')}</span></td>
                    <td>${it.is_dir ? '-' : fmtBytes(it.size)}</td>
                    <td class="muted">${fmtTime(it.mtime)}</td>
                    <td style="white-space:nowrap">
                        ${it.is_dir ? `<a class="btlink" data-term="${esc(it.path)}">终端</a> · ` : isImg(it.name) ? `<a class="btlink" data-img="${esc(it.path)}" data-name="${esc(it.name)}">预览</a> · ` : isArc(it.name) ? `<a class="btlink" data-unzip="${esc(it.path)}">解压</a> · ` : `<a class="btlink" data-edit="${esc(it.path)}">编辑</a> · `}
                        ${it.is_dir ? '' : `<a class="btlink" href="${apiUrl('/api/v1/files/download?path=' + encodeURIComponent(it.path))}">下载</a> · `}
                        <a class="btlink" data-ren="${esc(it.path)}" data-name="${esc(it.name)}">重命名</a> ·
                        <a class="danger" data-del="${esc(it.path)}">删除</a>
                    </td>
                </tr>`).join('')}</tbody>
            </table></div>`;
            const allChk = document.getElementById('f-all') as HTMLInputElement | null;
            if (allChk) {
                allChk.onchange = () => {
                    container.querySelectorAll<HTMLInputElement>('.f-chk').forEach(c => {
                        c.checked = allChk.checked;
                        if (c.checked) selected.add(c.value);
                        else selected.delete(c.value);
                    });
                    syncBatchBar();
                };
            }
        }

        container.querySelectorAll<HTMLInputElement>('.f-chk').forEach(c => {
            c.onclick = e => e.stopPropagation();
            c.onchange = () => {
                if (c.checked) selected.add(c.value);
                else selected.delete(c.value);
                syncBatchBar();
            };
        });
        container.querySelectorAll<HTMLElement>('[data-open]').forEach(el => {
            el.onclick = () => {
                const p = el.dataset.open!;
                const nm = el.dataset.name || '';
                if (el.dataset.dir === '1') load(p);
                else if (isImg(nm)) previewImage(p, nm);
                else openMonacoFile(p, () => load(cwd));
            };
        });
        container.querySelectorAll<HTMLElement>('[data-edit]').forEach(el => {
            el.onclick = () => openMonacoFile(el.dataset.edit!, () => load(cwd));
        });
        container.querySelectorAll<HTMLElement>('[data-img]').forEach(el => {
            el.onclick = () => previewImage(el.dataset.img!, el.dataset.name || '');
        });
        container.querySelectorAll<HTMLElement>('[data-unzip]').forEach(el => {
            el.onclick = async () => {
                const dest = prompt('解压到目录:', cwd);
                if (!dest) return;
                const r = await api('/files/extract', { method: 'POST', body: { archive: el.dataset.unzip, dest } });
                toast(r.msg, r.status ? 'ok' : 'err');
                if (r.status) load(cwd);
            };
        });
        container.querySelectorAll<HTMLElement>('[data-term]').forEach(el => {
            el.onclick = () => navigate(`/terminal?cwd=${encodeURIComponent(el.dataset.term!)}`);
        });
        container.querySelectorAll<HTMLElement>('[data-chmod]').forEach(el => {
            el.onclick = () => openPermModal([el.dataset.chmod!], el.dataset.mode, el.dataset.owner);
        });
        container.querySelectorAll<HTMLElement>('[data-ren]').forEach(el => {
            el.onclick = async () => {
                const name = prompt('新名称:', el.dataset.name || '');
                if (!name || name === el.dataset.name) return;
                const parent = el.dataset.ren!.slice(0, el.dataset.ren!.lastIndexOf('/')) || '';
                const r = await api('/files/rename', { method: 'POST', body: { from: el.dataset.ren, to: `${parent}/${name}` } });
                toast(r.msg, r.status ? 'ok' : 'err');
                if (r.status) load(cwd);
            };
        });
        container.querySelectorAll<HTMLElement>('[data-del]').forEach(el => {
            el.onclick = async () => {
                if (!confirm(`确定删除 ${el.dataset.del}？`)) return;
                const r = await api('/files/delete', { method: 'POST', body: { path: el.dataset.del } });
                toast(r.msg, r.status ? 'ok' : 'err');
                if (r.status) load(cwd);
            };
        });
        syncBatchBar();
    };

    document.getElementById('f-up')!.onclick = () => {
        const parts = cwd.split('/').filter(Boolean);
        parts.pop();
        load('/' + parts.join('/'));
    };
    document.getElementById('f-refresh')!.onclick = () => load(cwd);
    document.getElementById('f-path-input')!.onkeydown = e => {
        if (e.key === 'Enter') load((e.target as HTMLInputElement).value.trim() || '/');
    };
    document.getElementById('f-search')!.oninput = e => {
        search = (e.target as HTMLInputElement).value;
        load(cwd);
    };
    document.getElementById('f-rec')!.onchange = e => {
        recursive = (e.target as HTMLInputElement).checked;
        if (search) load(cwd);
    };
    document.getElementById('f-view')!.onclick = () => {
        viewMode = viewMode === 'grid' ? 'list' : 'grid';
        localStorage.setItem('ep_files_view', viewMode);
        document.getElementById('f-view')!.textContent = viewMode === 'grid' ? '列表' : '图标';
        load(cwd);
    };
    document.getElementById('f-term')!.onclick = () => navigate(`/terminal?cwd=${encodeURIComponent(cwd)}`);
    document.getElementById('f-new-file')!.onclick = async () => {
        const name = prompt('新建文件名:');
        if (!name) return;
        const r = await api('/files/create', { method: 'POST', body: { path: `${cwd === '/' ? '' : cwd}/${name}` } });
        toast(r.msg, r.status ? 'ok' : 'err');
        if (r.status) load(cwd);
    };
    document.getElementById('f-new-dir')!.onclick = async () => {
        const name = prompt('新建目录名:');
        if (!name) return;
        const r = await api('/files/mkdir', { method: 'POST', body: { path: `${cwd === '/' ? '' : cwd}/${name}` } });
        toast(r.msg, r.status ? 'ok' : 'err');
        if (r.status) load(cwd);
    };
    document.getElementById('f-remote-dl')!.onclick = () => {
        showModal({
            title: '远程下载',
            body: `<div class="form-row"><label>下载 URL</label><div class="field"><input class="input" id="rd-url" placeholder="https://..."></div></div>
                   <div class="form-row"><label>保存目录</label><div class="field"><input class="input" id="rd-dir" value="${esc(cwd)}"></div></div>
                   <div class="form-row"><label>文件名 (可选)</label><div class="field"><input class="input" id="rd-name" placeholder="留空自动提取"></div></div>`,
            buttons: [
                {
                    label: '开始下载',
                    cls: 'btn-success',
                    onClick: async (close, m) => {
                        const r = await api('/files/remote_download', {
                            method: 'POST',
                            body: {
                                url: (m.querySelector('#rd-url') as HTMLInputElement).value,
                                dest_dir: (m.querySelector('#rd-dir') as HTMLInputElement).value,
                                filename: (m.querySelector('#rd-name') as HTMLInputElement).value,
                            },
                        });
                        toast(r.msg, r.status ? 'ok' : 'err');
                        if (r.status) close();
                    },
                },
                { label: '取消', onClick: c => c() },
            ],
        });
    };
    document.getElementById('b-copy')!.onclick = () => {
        saveClip({ mode: 'copy', paths: Array.from(selected) });
        toast(`已复制 ${selected.size} 项，前往目标目录点粘贴`);
        syncBatchBar();
    };
    document.getElementById('b-cut')!.onclick = () => {
        saveClip({ mode: 'move', paths: Array.from(selected) });
        toast(`已剪切 ${selected.size} 项，前往目标目录点粘贴`);
        syncBatchBar();
    };
    document.getElementById('f-paste')!.onclick = async () => {
        if (!clipboard) return;
        const r = await api('/files/batch', { method: 'POST', body: { action: clipboard.mode, paths: clipboard.paths, dest_dir: cwd } });
        toast(r.msg, r.status ? 'ok' : 'err');
        if (r.status) {
            if (clipboard.mode === 'move') saveClip(null);
            load(cwd);
        }
    };
    document.getElementById('b-chmod')!.onclick = () => openPermModal(Array.from(selected));
    document.getElementById('b-zip')!.onclick = async () => {
        const out = prompt('压缩包路径 (.zip):', `${cwd === '/' ? '' : cwd}/archive.zip`);
        if (!out) return;
        const r = await api('/files/zip', { method: 'POST', body: { sources: Array.from(selected), output: out } });
        toast(r.msg, r.status ? 'ok' : 'err');
        if (r.status) load(cwd);
    };
    document.getElementById('b-del')!.onclick = async () => {
        if (!confirm(`确定删除选中的 ${selected.size} 项？`)) return;
        const r = await api('/files/batch', { method: 'POST', body: { action: 'delete', paths: Array.from(selected) } });
        toast(r.msg, r.status ? 'ok' : 'err');
        if (r.status) load(cwd);
    };
    const picker = document.getElementById('f-file-picker') as HTMLInputElement;
    document.getElementById('f-upload')!.onclick = () => picker.click();
    picker.onchange = async () => {
        if (!picker.files?.length) return;
        const fd = new FormData();
        fd.append('dir', cwd);
        for (const f of Array.from(picker.files)) fd.append('file', f);
        const r = await api('/files/upload', { method: 'POST', body: fd });
        toast(r.msg, r.status ? 'ok' : 'err');
        picker.value = '';
        if (r.status) load(cwd);
    };
    document.getElementById('f-recycle')!.onclick = async () => {
        const r = await api<any[]>('/files/recycle');
        if (!r.status) return toast(r.msg, 'err');
        const list = r.data || [];
        const body = list.length
            ? `<table class="ep-table"><thead><tr><th>名称</th><th>原路径</th><th>时间</th><th>操作</th></tr></thead><tbody>
                ${list.map(it => `<tr><td>${esc(it.name)}</td><td class="muted">${esc(it.origin_path)}</td><td class="muted">${esc(it.deleted_at)}</td><td><a class="btlink" data-restore="${esc(it.id)}">还原</a></td></tr>`).join('')}
              </tbody></table>`
            : '<div class="muted" style="text-align:center;padding:24px">回收站为空</div>';
        showModal({
            title: '回收站',
            body,
            buttons: [
                {
                    label: '清空回收站',
                    cls: 'btn-danger',
                    onClick: async close => {
                        if (!confirm('彻底清空回收站？')) return;
                        const cr = await api('/files/recycle/empty', { method: 'POST' });
                        toast(cr.msg, cr.status ? 'ok' : 'err');
                        close();
                    },
                },
                { label: '关闭', onClick: close => close() },
            ],
            onMount: (el, close) => {
                el.querySelectorAll<HTMLElement>('[data-restore]').forEach(a => {
                    a.onclick = async () => {
                        const rr = await api('/files/recycle/restore', { method: 'POST', body: { id: a.dataset.restore } });
                        toast(rr.msg, rr.status ? 'ok' : 'err');
                        if (rr.status) { close(); load(cwd); }
                    };
                });
            },
        });
    };

    load(cwd);
    return () => {};
}

function viewTerminal(host: HTMLElement, query: URLSearchParams): () => void {
    const initialCwd = query.get('cwd') || '';
    let fontSize = Number.parseInt(localStorage.getItem('ep_term_font') || '14', 10) || 14;
    let seq = 1;
    let activeId = '';
    const tabs: Array<{ id: string; title: string; state: string; term: any; pane: HTMLElement }> = [];

    host.innerHTML = `<div class="ep-term-card">
        <div class="ep-term-tabs">
            <div class="ep-term-tab-list" id="t-tabs"></div>
            <div style="display:flex;gap:6px;align-items:center">
                <button class="btn-term" id="t-add">+ 新终端</button>
                <button class="btn-term" id="t-dec">A-</button>
                <button class="btn-term" id="t-inc">A+</button>
                <button class="btn-term" id="t-copy">复制</button>
                <button class="btn-term" id="t-clear">清屏</button>
            </div>
        </div>
        <div class="ep-term-body" id="t-body"></div>
    </div>`;

    const tabList = document.getElementById('t-tabs')!;
    const termBody = document.getElementById('t-body')!;

    const renderTabs = () => {
        tabList.innerHTML = tabs.map(t => `<div class="ep-term-tab ${t.id === activeId ? 'active' : ''}" data-tid="${t.id}">
            <span style="color:${t.state === 'connected' ? '#56d364' : t.state === 'error' ? '#ffa198' : '#8b949e'}">●</span>
            <span>${esc(t.title)}</span>
            ${tabs.length > 1 ? `<span data-close="${t.id}" style="opacity:.6">×</span>` : ''}
        </div>`).join('');
        tabList.querySelectorAll<HTMLElement>('[data-tid]').forEach(el => {
            el.onclick = e => {
                if ((e.target as HTMLElement).dataset.close) return;
                activate(el.dataset.tid!);
            };
        });
        tabList.querySelectorAll<HTMLElement>('[data-close]').forEach(el => {
            el.onclick = () => closeTab(el.dataset.close!);
        });
    };

    const activate = (id: string) => {
        activeId = id;
        for (const t of tabs) {
            t.pane.classList.toggle('active', t.id === id);
            if (t.id === id) setTimeout(() => { t.term?.fit(); t.term?.focus(); }, 20);
        }
        renderTabs();
    };

    const closeTab = (id: string) => {
        const idx = tabs.findIndex(t => t.id === id);
        if (idx === -1) return;
        tabs[idx].term?.dispose();
        tabs[idx].pane.remove();
        tabs.splice(idx, 1);
        if (tabs.length) activate(tabs[Math.max(0, idx - 1)].id);
        renderTabs();
    };

    const addTab = async (cwd = '') => {
        try {
            await loadAsset('terminal');
        } catch (e: any) {
            toast(e?.message || '终端模块加载失败', 'err');
            return;
        }
        const id = `t${seq++}`;
        const pane = document.createElement('div');
        pane.className = 'ep-term-pane';
        termBody.appendChild(pane);
        const tab = {
            id,
            title: cwd ? cwd.split('/').pop() || '终端' : `终端 ${seq - 1}`,
            state: 'connecting',
            term: null as any,
            pane,
        };
        tabs.push(tab);
        activate(id);
        tab.term = (window as any).__EP_MOUNT_TERM__({
            container: pane,
            wsUrl: wsUrl('terminal', cwd ? { cwd } : {}),
            fontSize,
            onState: (st: string) => {
                tab.state = st;
                renderTabs();
            },
        });
    };

    document.getElementById('t-add')!.onclick = () => addTab('');
    document.getElementById('t-dec')!.onclick = () => {
        fontSize = Math.max(11, fontSize - 1);
        localStorage.setItem('ep_term_font', String(fontSize));
        tabs.forEach(t => t.term?.setFontSize(fontSize));
    };
    document.getElementById('t-inc')!.onclick = () => {
        fontSize = Math.min(22, fontSize + 1);
        localStorage.setItem('ep_term_font', String(fontSize));
        tabs.forEach(t => t.term?.setFontSize(fontSize));
    };
    document.getElementById('t-copy')!.onclick = async () => {
        const t = tabs.find(x => x.id === activeId);
        if (t && (await t.term?.copySelection())) toast('已复制', 'ok');
    };
    document.getElementById('t-clear')!.onclick = () => {
        tabs.find(x => x.id === activeId)?.term?.clear();
    };

    addTab(initialCwd);
    return () => {
        tabs.forEach(t => t.term?.dispose());
    };
}

function viewSites(host: HTMLElement): () => void {
    let types: any[] = [];
    let filterType = -1;
    const selected = new Set<number>();

    host.innerHTML = `<div class="card">
        <div class="card-title"><span>网站管理</span><select class="select" id="s-type-filter" style="width:140px"><option value="-1">全部分类</option></select></div>
        <div class="card-body">
            <div class="toolbar">
                <div class="toolbar-group">
                    <button class="btn btn-success" id="s-add">添加站点</button>
                    <button class="btn" id="s-default-page">修改默认页</button>
                    <button class="btn" id="s-default-site">默认站点</button>
                    <button class="btn" id="s-types">分类管理</button>
                    <button class="btn" id="s-refresh">刷新</button>
                </div>
                <div class="toolbar-group">
                    <span id="s-batch" style="display:none;gap:6px;align-items:center">
                        <button class="btn btn-sm" id="s-move">移动至分类</button>
                        <button class="btn btn-sm btn-danger" id="s-bdel">删除选中</button>
                    </span>
                    <input class="input" id="s-search" placeholder="搜索域名/备注" style="width:160px">
                </div>
            </div>
            <div class="table-wrap"><table class="ep-table">
                <thead><tr><th style="width:28px"><input type="checkbox" id="s-all"></th><th>域名</th><th>状态</th><th>根目录</th><th>到期时间</th><th>备注</th><th>操作</th></tr></thead>
                <tbody id="s-tbody"></tbody>
            </table></div>
        </div>
    </div>`;

    const syncBatch = () => {
        (document.getElementById('s-batch')!).style.display = selected.size > 0 ? 'flex' : 'none';
    };

    const loadTypes = async () => {
        const r = await api<any[]>('/sites/types');
        types = r.data || [];
        const sel = document.getElementById('s-type-filter') as HTMLSelectElement;
        sel.innerHTML = `<option value="-1">全部分类</option><option value="0">默认分类</option>` +
            types.map(t => `<option value="${t.id}" ${t.id === filterType ? 'selected' : ''}>${esc(t.name)}</option>`).join('');
    };

    const openSiteSettings = (site: any) => {
        let edHandle: any = null;
        let curTab = 'base';
        const wrap = document.createElement('div');
        wrap.style.cssText = 'display:flex;flex-direction:column;height:100%;min-height:0';
        wrap.innerHTML = `<div class="tabs">
            <button class="tab-btn active" data-st="base">基本设置</button>
            <button class="tab-btn" data-st="domains">域名绑定</button>
            <button class="tab-btn" data-st="conf">配置文件</button>
            <button class="tab-btn" data-st="rewrite">伪静态</button>
        </div><div id="ss-pane" style="flex:1;min-height:0;display:flex;flex-direction:column;overflow:auto"></div>`;

        const renderTab = async (tab: string) => {
            curTab = tab;
            edHandle?.dispose();
            edHandle = null;
            const pane = wrap.querySelector('#ss-pane') as HTMLElement;
            if (tab === 'base') {
                pane.innerHTML = `
                    <div class="form-row"><label>网站目录</label><div class="field"><input class="input" id="ss-path" value="${esc(site.path)}"></div></div>
                    <div class="form-row"><label>默认文档</label><div class="field"><input class="input" id="ss-idx" value="${esc(site.index || 'index.html,index.htm')}"></div></div>
                    <div class="form-row"><label>分类</label><div class="field"><select class="select" id="ss-tid"><option value="0">默认分类</option>${types.map(t => `<option value="${t.id}" ${t.id === site.type_id ? 'selected' : ''}>${esc(t.name)}</option>`).join('')}</select></div></div>
                    <div class="form-row"><label>到期时间</label><div class="field"><input class="input" id="ss-edate" value="${esc(site.edate || '0000-00-00')}"></div></div>
                    <div class="form-row"><label>备注</label><div class="field"><input class="input" id="ss-ps" value="${esc(site.ps || '')}"></div></div>
                    <div class="form-row"><label></label><div class="field"><button class="btn btn-success" id="ss-save-base">保存设置</button></div></div>`;
                pane.querySelector('#ss-save-base')!.addEventListener('click', async () => {
                    const rr = await api(`/sites/${site.id}`, {
                        method: 'POST',
                        body: {
                            path: (pane.querySelector('#ss-path') as HTMLInputElement).value,
                            index: (pane.querySelector('#ss-idx') as HTMLInputElement).value,
                            type_id: Number((pane.querySelector('#ss-tid') as HTMLSelectElement).value),
                            edate: (pane.querySelector('#ss-edate') as HTMLInputElement).value,
                            ps: (pane.querySelector('#ss-ps') as HTMLInputElement).value,
                        },
                    });
                    toast(rr.msg, rr.status ? 'ok' : 'err');
                    if (rr.status) load();
                });
            } else if (tab === 'domains') {
                const dr = await api<any[]>(`/sites/${site.id}/domains`);
                const list = dr.data || [];
                pane.innerHTML = `<div class="toolbar"><div class="toolbar-group"><input class="input" id="sd-name" placeholder="新增域名"><input class="input" id="sd-port" type="number" value="80" style="width:80px"><button class="btn btn-success btn-sm" id="sd-add">绑定</button></div></div>
                    <table class="ep-table"><thead><tr><th>域名</th><th>端口</th><th>操作</th></tr></thead><tbody>
                    ${list.map(d => `<tr><td>${esc(d.name)}</td><td>${d.port}</td><td>${d.main ? '<span class="muted">主域名</span>' : `<a class="danger" data-ddel="${d.id}">解绑</a>`}</td></tr>`).join('')}
                    </tbody></table>`;
                pane.querySelector('#sd-add')?.addEventListener('click', async () => {
                    const rr = await api(`/sites/${site.id}/domains`, {
                        method: 'POST',
                        body: { name: (pane.querySelector('#sd-name') as HTMLInputElement).value, port: Number((pane.querySelector('#sd-port') as HTMLInputElement).value) || 80 },
                    });
                    toast(rr.msg, rr.status ? 'ok' : 'err');
                    if (rr.status) renderTab('domains');
                });
                pane.querySelectorAll<HTMLElement>('[data-ddel]').forEach(a => {
                    a.onclick = async () => {
                        const rr = await api(`/domains/${a.dataset.ddel}`, { method: 'DELETE' });
                        toast(rr.msg, rr.status ? 'ok' : 'err');
                        renderTab('domains');
                    };
                });
            } else {
                const cr = await api(`/sites/${site.id}/config`, { query: { kind: tab } });
                if (!cr.status || !cr.data) return;
                try { await loadAsset('editor'); } catch { return toast('编辑器加载失败', 'err'); }
                pane.innerHTML = `<div style="display:flex;justify-content:space-between;align-items:center;margin-bottom:6px"><small class="muted">${esc(cr.data.path)}　(Ctrl+S 保存)</small><button class="btn btn-success btn-sm" id="sc-save">保存配置</button></div><div class="editor-container" id="sc-ed" style="min-height:360px"></div>`;
                const saveConf = async () => {
                    if (!edHandle) return;
                    const rr = await api(`/sites/${site.id}/config`, { method: 'POST', body: { kind: curTab, data: edHandle.getValue() } });
                    toast(rr.msg, rr.status ? 'ok' : 'err');
                };
                edHandle = (window as any).__EP_MOUNT_MONACO__({
                    container: pane.querySelector('#sc-ed')!,
                    value: cr.data.data,
                    path: cr.data.path,
                    onSave: saveConf,
                });
                pane.querySelector('#sc-save')!.addEventListener('click', saveConf);
            }
        };

        wrap.querySelectorAll<HTMLButtonElement>('.tab-btn').forEach(btn => {
            btn.onclick = () => {
                wrap.querySelectorAll('.tab-btn').forEach(b => b.classList.remove('active'));
                btn.classList.add('active');
                renderTab(btn.dataset.st!);
            };
        });

        showModal({
            title: `站点设置 [${site.name}]`,
            body: wrap,
            bodyClass: 'editor-body',
            wide: true,
            onMount: () => renderTab('base'),
            onClose: () => { edHandle?.dispose(); edHandle = null; },
        });
    };

    const load = async () => {
        await loadTypes();
        const search = (document.getElementById('s-search') as HTMLInputElement).value;
        const r = await api<any[]>('/sites', { query: { search, type_id: filterType } });
        selected.clear();
        const tbody = document.getElementById('s-tbody')!;
        const items = r.data || [];
        if (!items.length) {
            tbody.innerHTML = `<tr><td colspan="7" class="muted" style="text-align:center;padding:20px">暂无站点</td></tr>`;
            syncBatch();
            return;
        }
        tbody.innerHTML = items.map(s => `<tr>
            <td><input type="checkbox" class="s-chk" value="${s.id}"></td>
            <td><strong>${esc(s.name)}</strong></td>
            <td><span class="badge ${s.status === '1' ? 'badge-ok' : 'badge-warn'}">${s.status === '1' ? '运行中' : '已停止'}</span></td>
            <td><a class="btlink" data-dir="${esc(s.path)}">${esc(s.path)}</a></td>
            <td class="muted">${esc(s.edate === '0000-00-00' ? '永久' : s.edate)}</td>
            <td class="muted">${esc(s.ps)}</td>
            <td style="white-space:nowrap">
                <a class="btlink" data-cfg="${s.id}">设置</a> ·
                <a class="btlink" data-toggle="${s.id}" data-st="${s.status === '1' ? '0' : '1'}">${s.status === '1' ? '停止' : '启动'}</a> ·
                <a class="danger" data-del="${s.id}">删除</a>
            </td>
        </tr>`).join('');
        const all = document.getElementById('s-all') as HTMLInputElement;
        all.checked = false;
        all.onchange = () => {
            tbody.querySelectorAll<HTMLInputElement>('.s-chk').forEach(c => {
                c.checked = all.checked;
                if (c.checked) selected.add(Number(c.value)); else selected.delete(Number(c.value));
            });
            syncBatch();
        };
        tbody.querySelectorAll<HTMLInputElement>('.s-chk').forEach(c => {
            c.onchange = () => { if (c.checked) selected.add(Number(c.value)); else selected.delete(Number(c.value)); syncBatch(); };
        });
        tbody.querySelectorAll<HTMLElement>('[data-dir]').forEach(el => {
            el.onclick = () => { localStorage.setItem('ep_files_cwd', el.dataset.dir!); navigate('/files'); };
        });
        tbody.querySelectorAll<HTMLElement>('[data-cfg]').forEach(el => {
            el.onclick = () => {
                const s = items.find(x => x.id === Number(el.dataset.cfg));
                if (s) openSiteSettings(s);
            };
        });
        tbody.querySelectorAll<HTMLElement>('[data-toggle]').forEach(el => {
            el.onclick = async () => {
                const rr = await api(`/sites/${el.dataset.toggle}/status`, { method: 'POST', body: { status: el.dataset.st } });
                toast(rr.msg, rr.status ? 'ok' : 'err');
                load();
            };
        });
        tbody.querySelectorAll<HTMLElement>('[data-del]').forEach(el => {
            el.onclick = async () => {
                if (!confirm('删除此站点记录？')) return;
                const rr = await api(`/sites/${el.dataset.del}`, { method: 'DELETE' });
                toast(rr.msg, rr.status ? 'ok' : 'err');
                load();
            };
        });
        syncBatch();
    };

    document.getElementById('s-type-filter')!.onchange = e => {
        filterType = Number((e.target as HTMLSelectElement).value);
        load();
    };
    document.getElementById('s-refresh')!.onclick = load;
    document.getElementById('s-search')!.oninput = load;
    document.getElementById('s-bdel')!.onclick = async () => {
        if (!confirm(`确定删除选中的 ${selected.size} 个站点？`)) return;
        const r = await api('/sites/batch_delete', { method: 'POST', body: { ids: Array.from(selected) } });
        toast(r.msg, r.status ? 'ok' : 'err');
        load();
    };
    document.getElementById('s-move')!.onclick = () => {
        showModal({
            title: '移动选中站点至分类',
            body: `<div class="form-row"><label>目标分类</label><div class="field"><select class="select" id="sm-tid"><option value="0">默认分类</option>${types.map(t => `<option value="${t.id}">${esc(t.name)}</option>`).join('')}</select></div></div>`,
            buttons: [
                {
                    label: '移动',
                    cls: 'btn-success',
                    onClick: async (close, m) => {
                        const r = await api('/sites/move', { method: 'POST', body: { ids: Array.from(selected), type_id: Number((m.querySelector('#sm-tid') as HTMLSelectElement).value) } });
                        toast(r.msg, r.status ? 'ok' : 'err');
                        if (r.status) { close(); load(); }
                    },
                },
                { label: '取消', onClick: c => c() },
            ],
        });
    };
    document.getElementById('s-types')!.onclick = () => {
        const renderTypesModal = () => {
            showModal({
                title: '网站分类管理',
                body: `<div class="toolbar"><div class="toolbar-group"><input class="input" id="st-new" placeholder="新分类名称"><button class="btn btn-success btn-sm" id="st-add">添加</button></div></div>
                       <table class="ep-table"><thead><tr><th>名称</th><th>操作</th></tr></thead><tbody>
                       ${types.map(t => `<tr><td>${esc(t.name)}</td><td><a class="btlink" data-tr="${t.id}" data-tn="${esc(t.name)}">重命名</a> · <a class="danger" data-td="${t.id}">删除</a></td></tr>`).join('') || '<tr><td colspan="2" class="muted" style="text-align:center">暂无分类</td></tr>'}
                       </tbody></table>`,
                onMount: (el, close) => {
                    el.querySelector('#st-add')?.addEventListener('click', async () => {
                        const name = (el.querySelector('#st-new') as HTMLInputElement).value.trim();
                        if (!name) return;
                        const rr = await api('/sites/types', { method: 'POST', body: { name } });
                        toast(rr.msg, rr.status ? 'ok' : 'err');
                        if (rr.status) { close(); await load(); renderTypesModal(); }
                    });
                    el.querySelectorAll<HTMLElement>('[data-tr]').forEach(a => {
                        a.onclick = async () => {
                            const name = prompt('新名称:', a.dataset.tn || '');
                            if (!name) return;
                            const rr = await api(`/sites/types/${a.dataset.tr}`, { method: 'POST', body: { name } });
                            toast(rr.msg, rr.status ? 'ok' : 'err');
                            if (rr.status) { close(); await load(); renderTypesModal(); }
                        };
                    });
                    el.querySelectorAll<HTMLElement>('[data-td]').forEach(a => {
                        a.onclick = async () => {
                            const rr = await api(`/sites/types/${a.dataset.td}`, { method: 'DELETE' });
                            toast(rr.msg, rr.status ? 'ok' : 'err');
                            if (rr.status) { close(); await load(); renderTypesModal(); }
                        };
                    });
                },
            });
        };
        renderTypesModal();
    };
    document.getElementById('s-default-site')!.onclick = async () => {
        const r = await api('/sites/default');
        const cur = r.data?.default_site || '';
        const sr = await api<any[]>('/sites', { query: { type_id: -1 } });
        const list = sr.data || [];
        showModal({
            title: '设置默认站点',
            body: `<div class="form-row"><label>默认站点</label><div class="field"><select class="select" id="ds-sel"><option value="">未设置</option>${list.map(s => `<option value="${esc(s.name)}" ${s.name === cur ? 'selected' : ''}>${esc(s.name)}</option>`).join('')}</select></div></div>`,
            buttons: [
                {
                    label: '保存',
                    cls: 'btn-success',
                    onClick: async (close, m) => {
                        const rr = await api('/sites/default', { method: 'POST', body: { default_site: (m.querySelector('#ds-sel') as HTMLSelectElement).value } });
                        toast(rr.msg, rr.status ? 'ok' : 'err');
                        if (rr.status) close();
                    },
                },
                { label: '取消', onClick: c => c() },
            ],
        });
    };
    document.getElementById('s-default-page')!.onclick = async () => {
        const r = await api('/sites/default');
        try { await loadAsset('editor'); } catch { return toast('编辑器加载失败', 'err'); }
        let ed: any = null;
        const wrap = document.createElement('div');
        wrap.style.cssText = 'display:flex;flex-direction:column;flex:1;min-height:0';
        wrap.innerHTML = `<div class="editor-container" id="dp-ed"></div>`;
        const save = async () => {
            if (!ed) return;
            const rr = await api('/sites/default', { method: 'POST', body: { page: ed.getValue() } });
            toast(rr.msg, rr.status ? 'ok' : 'err');
        };
        showModal({
            title: '修改默认页 (default.html)',
            body: wrap,
            bodyClass: 'editor-body',
            wide: true,
            buttons: [{ label: '保存', cls: 'btn-success', onClick: save }, { label: '关闭', onClick: c => c() }],
            onMount: () => {
                ed = (window as any).__EP_MOUNT_MONACO__({ container: wrap.querySelector('#dp-ed')!, value: r.data?.page || '<h1>Welcome</h1>', path: 'default.html', onSave: save });
            },
            onClose: () => ed?.dispose(),
        });
    };
    document.getElementById('s-add')!.onclick = () => {
        showModal({
            title: '添加站点',
            body: `<div class="form-row"><label>域名</label><div class="field"><input class="input" id="ns-name" placeholder="example.com"></div></div>
                   <div class="form-row"><label>根目录</label><div class="field"><input class="input" id="ns-path" placeholder="留空默认 /opt/edgepanel/wwwroot/域名"></div></div>
                   <div class="form-row"><label>分类</label><div class="field"><select class="select" id="ns-tid"><option value="0">默认分类</option>${types.map(t => `<option value="${t.id}">${esc(t.name)}</option>`).join('')}</select></div></div>
                   <div class="form-row"><label>备注</label><div class="field"><input class="input" id="ns-ps"></div></div>`,
            buttons: [
                {
                    label: '创建',
                    cls: 'btn-success',
                    onClick: async (close, m) => {
                        const name = (m.querySelector('#ns-name') as HTMLInputElement).value.trim();
                        const path = (m.querySelector('#ns-path') as HTMLInputElement).value.trim();
                        const ps = (m.querySelector('#ns-ps') as HTMLInputElement).value.trim();
                        const type_id = Number((m.querySelector('#ns-tid') as HTMLSelectElement).value);
                        const r = await api('/sites', { method: 'POST', body: { name, path, ps, type_id } });
                        toast(r.msg, r.status ? 'ok' : 'err');
                        if (r.status) { close(); load(); }
                    },
                },
                { label: '取消', onClick: close => close() },
            ],
        });
    };
    load();
    return () => {};
}

function viewMonitor(host: HTMLElement): () => void {
    type ChartKey = 'load' | 'cpu' | 'mem' | 'disk' | 'net';
    const modeMap: Record<ChartKey, string> = { load: 'live', cpu: 'live', mem: 'live', disk: 'live', net: 'live' };
    let monEnabled = false;

    const rangeBarHtml = (k: ChartKey) => `
        <div class="range-bar" data-k="${k}">
            <span class="gt on" data-r="live">实时</span>
            <span class="gt" data-r="yesterday">昨天</span>
            <span class="gt" data-r="today">今天</span>
            <span class="gt" data-r="7d">7天</span>
            <span class="gt" data-r="30d">30天</span>
            <span class="gt" data-r="custom">自定义</span>
        </div>`;

    host.innerHTML = `<div class="card"><div class="card-body">
        <div class="toolbar" style="margin:0">
            <div class="toolbar-group">
                <label style="display:flex;align-items:center;gap:5px"><input type="checkbox" id="m-en"> 开启监控</label>
                <span class="muted">保存天数:</span>
                <input class="input" id="m-days" type="number" min="1" max="90" value="7" style="width:68px">
                <label style="display:flex;align-items:center;gap:5px;margin-left:8px"><input type="checkbox" id="m-stat-all"> 仅统计外网</label>
                <button class="btn btn-success btn-sm" id="m-save">保存</button>
                <button class="btn btn-danger btn-sm" id="m-clear">清空记录</button>
            </div>
            <div class="toolbar-group">
                <span class="muted" id="m-hint" style="font-size:12px"></span>
            </div>
        </div>
    </div></div>
    <div class="card"><div class="card-title"><span>平均负载 (1m / 5m / 15m)</span>${rangeBarHtml('load')}</div><div class="card-body"><div class="chart-box" id="m-ld" style="height:240px"></div></div></div>
    <div class="grid-2">
        <div class="card"><div class="card-title"><span>CPU 使用率</span>${rangeBarHtml('cpu')}</div><div class="card-body"><div class="chart-box" id="m-cpu" style="height:220px"></div></div></div>
        <div class="card"><div class="card-title"><span>内存使用率</span>${rangeBarHtml('mem')}</div><div class="card-body"><div class="chart-box" id="m-mem" style="height:220px"></div></div></div>
        <div class="card"><div class="card-title"><span>磁盘 IO (读取 / 写入)</span>${rangeBarHtml('disk')}</div><div class="card-body"><div class="chart-box" id="m-disk" style="height:220px"></div></div></div>
        <div class="card"><div class="card-title"><span>网络 IO (上行 / 下行)</span>${rangeBarHtml('net')}</div><div class="card-body"><div class="chart-box" id="m-net" style="height:220px"></div></div></div>
    </div>
    <div class="card"><div class="card-title">系统服务 (systemd)</div><div class="card-body table-wrap">
        <table class="ep-table"><thead><tr><th>服务</th><th>状态</th><th>说明</th><th>操作</th></tr></thead><tbody id="m-svc"></tbody></table>
    </div></div>`;

    const fmtTs = (sec: number, showDate = false) => {
        const d = new Date(sec * 1000);
        const hm = `${String(d.getHours()).padStart(2, '0')}:${String(d.getMinutes()).padStart(2, '0')}`;
        if (!showDate) return `${hm}:${String(d.getSeconds()).padStart(2, '0')}`;
        return `${String(d.getMonth() + 1).padStart(2, '0')}-${String(d.getDate()).padStart(2, '0')} ${hm}`;
    };

    const live: any = { labels: [] as string[], cpu: [] as number[], mem: [] as number[], l1: [] as number[], l5: [] as number[], l15: [] as number[], up: [] as number[], dn: [] as number[], dr: [] as number[], dw: [] as number[] };

    const drawChart = (k: ChartKey, src: { labels: string[]; cpu: number[]; mem: number[]; l1: number[]; l5: number[]; l15: number[]; up: number[]; dn: number[]; dr: number[]; dw: number[] }, emptyText?: string) => {
        const opts = { labels: src.labels, emptyText };
        if (k === 'load') {
            const el = document.getElementById('m-ld');
            if (el) renderLineChart(el, [{ name: '1分钟', color: '#20a53a', data: src.l1 }, { name: '5分钟', color: '#e6a23c', data: src.l5 }, { name: '15分钟', color: '#1890ff', data: src.l15 }], v => v.toFixed(2), opts);
        } else if (k === 'cpu') {
            const el = document.getElementById('m-cpu');
            if (el) renderLineChart(el, [{ name: 'CPU%', color: '#20a53a', data: src.cpu }], v => `${v.toFixed(0)}%`, { ...opts, yMax: 100 });
        } else if (k === 'mem') {
            const el = document.getElementById('m-mem');
            if (el) renderLineChart(el, [{ name: '内存%', color: '#1890ff', data: src.mem }], v => `${v.toFixed(0)}%`, { ...opts, yMax: 100 });
        } else if (k === 'disk') {
            const el = document.getElementById('m-disk');
            if (el) renderLineChart(el, [{ name: '读取', color: '#ff4683', data: src.dr }, { name: '写入', color: '#2ea5ba', data: src.dw }], v => fmtBytes(v) + '/s', opts);
        } else if (k === 'net') {
            const el = document.getElementById('m-net');
            if (el) renderLineChart(el, [{ name: '上行', color: '#ff8c00', data: src.up }, { name: '下行', color: '#1e90ff', data: src.dn }], v => fmtBytes(v) + '/s', opts);
        }
    };

    const loadChartRange = async (k: ChartKey, query: Record<string, string | number>) => {
        const r = await api<any[]>('/monitor/history', { query });
        const pts = r.data || [];
        const hint = monEnabled
            ? '暂无该时间段数据（采集周期为 60 秒）'
            : '历史监控尚未开启，请勾选「开启监控」并保存；或切换为「实时」';
        drawChart(k, {
            labels: pts.map(p => fmtTs(p.addtime, true)),
            cpu: pts.map(p => p.cpu),
            mem: pts.map(p => p.mem),
            l1: pts.map(p => p.load_one),
            l5: pts.map(p => p.load_five),
            l15: pts.map(p => p.load_fifteen),
            up: pts.map(p => p.net_up),
            dn: pts.map(p => p.net_down),
            dr: pts.map(p => p.disk_read_bytes || 0),
            dw: pts.map(p => p.disk_write_bytes || 0),
        }, pts.length ? undefined : hint);
    };

    const rangeQuery = (r: string): Record<string, string | number> => {
        const now = Math.floor(Date.now() / 1000);
        const d = new Date();
        d.setHours(0, 0, 0, 0);
        const todayStart = Math.floor(d.getTime() / 1000);
        if (r === 'yesterday') return { start: todayStart - 86400, end: todayStart - 1 };
        if (r === 'today') return { start: todayStart, end: now };
        if (r === '7d') return { hours: 168 };
        return { hours: 720 };
    };

    const syncHint = () => {
        const h = document.getElementById('m-hint');
        if (h) h.textContent = monEnabled ? '● 历史采集已开启（每 60s 记录）' : '○ 历史采集未开启（仅实时可见）';
    };

    api('/monitor/settings').then(r => {
        if (!r.status || !r.data) return;
        monEnabled = !!r.data.enabled;
        (document.getElementById('m-en') as HTMLInputElement).checked = monEnabled;
        (document.getElementById('m-days') as HTMLInputElement).value = String(r.data.days || 7);
        (document.getElementById('m-stat-all') as HTMLInputElement).checked = !!r.data.stat_all;
        syncHint();
    });
    document.getElementById('m-save')!.onclick = async () => {
        const enabled = (document.getElementById('m-en') as HTMLInputElement).checked;
        const days = Number((document.getElementById('m-days') as HTMLInputElement).value) || 7;
        const stat_all = (document.getElementById('m-stat-all') as HTMLInputElement).checked;
        const r = await api('/monitor/settings', { method: 'POST', body: { enabled, days, stat_all } });
        toast(r.msg, r.status ? 'ok' : 'err');
        if (r.status) { monEnabled = enabled; syncHint(); }
    };
    document.getElementById('m-clear')!.onclick = async () => {
        if (!confirm('清空所有历史监控数据？')) return;
        const r = await api('/monitor/clear', { method: 'POST' });
        toast(r.msg, r.status ? 'ok' : 'err');
        (['load', 'cpu', 'mem', 'disk', 'net'] as ChartKey[]).forEach(k => {
            if (modeMap[k] !== 'live') loadChartRange(k, rangeQuery(modeMap[k]));
        });
    };

    host.querySelectorAll<HTMLElement>('.range-bar').forEach(bar => {
        const k = bar.dataset.k as ChartKey;
        bar.querySelectorAll<HTMLElement>('.gt').forEach(btn => {
            btn.onclick = () => {
                const r = btn.dataset.r!;
                if (r === 'custom') {
                    const pad = (n: number) => String(n).padStart(2, '0');
                    const toLocal = (dt: Date) => `${dt.getFullYear()}-${pad(dt.getMonth() + 1)}-${pad(dt.getDate())}T${pad(dt.getHours())}:${pad(dt.getMinutes())}`;
                    const endD = new Date();
                    const startD = new Date(endD.getTime() - 24 * 3600 * 1000);
                    showModal({
                        title: '自定义查询时间范围',
                        body: `<div class="form-row"><label>开始时间</label><div class="field"><input class="input" id="mc-s" type="datetime-local" value="${toLocal(startD)}"></div></div>
                               <div class="form-row"><label>结束时间</label><div class="field"><input class="input" id="mc-e" type="datetime-local" value="${toLocal(endD)}"></div></div>`,
                        buttons: [
                            {
                                label: '查询',
                                cls: 'btn-success',
                                onClick: (close, m) => {
                                    const s = Math.floor(new Date((m.querySelector('#mc-s') as HTMLInputElement).value).getTime() / 1000);
                                    const e = Math.floor(new Date((m.querySelector('#mc-e') as HTMLInputElement).value).getTime() / 1000);
                                    if (!s || !e) return toast('时间格式无效', 'err');
                                    bar.querySelectorAll('.gt').forEach(x => x.classList.remove('on'));
                                    btn.classList.add('on');
                                    modeMap[k] = 'custom';
                                    close();
                                    loadChartRange(k, { start: s, end: e });
                                },
                            },
                            { label: '取消', onClick: c => c() },
                        ],
                    });
                    return;
                }
                bar.querySelectorAll('.gt').forEach(x => x.classList.remove('on'));
                btn.classList.add('on');
                modeMap[k] = r;
                if (r === 'live') drawChart(k, live);
                else loadChartRange(k, rangeQuery(r));
            };
        });
    });

    const loadSvc = async () => {
        const r = await api<any[]>('/services');
        const tbody = document.getElementById('m-svc')!;
        tbody.innerHTML = (r.data || []).slice(0, 60).map(s => `<tr>
            <td>${esc(s.unit)}</td>
            <td><span class="badge ${s.active === 'active' ? 'badge-ok' : 'badge-warn'}">${esc(s.active)}/${esc(s.sub)}</span></td>
            <td class="muted">${esc(s.description)}</td>
            <td style="white-space:nowrap">
                <a class="btlink" data-svc="${esc(s.unit)}" data-act="restart">重启</a> ·
                <a class="btlink" data-svc="${esc(s.unit)}" data-act="${s.active === 'active' ? 'stop' : 'start'}">${s.active === 'active' ? '停止' : '启动'}</a>
            </td>
        </tr>`).join('');
        tbody.querySelectorAll<HTMLElement>('[data-svc]').forEach(a => {
            a.onclick = async () => {
                const rr = await api('/services/control', { method: 'POST', body: { unit: a.dataset.svc, action: a.dataset.act } });
                toast(rr.msg, rr.status ? 'ok' : 'err');
                loadSvc();
            };
        });
    };

    const ws = new WebSocket(wsUrl('metrics'));
    ws.onmessage = ev => {
        const s = JSON.parse(ev.data);
        live.labels.push(fmtTs(s.timestamp || Date.now() / 1000, false));
        live.cpu.push(s.cpu ?? 0);
        live.mem.push(s.memory[1] ? (s.memory[0] / s.memory[1]) * 100 : 0);
        live.l1.push(s.load[0]); live.l5.push(s.load[1]); live.l15.push(s.load[2]);
        live.up.push(s.up ?? 0); live.dn.push(s.down ?? 0);
        live.dr.push(s.disk_read_bps ?? 0); live.dw.push(s.disk_write_bps ?? 0);
        if (live.labels.length > 60) {
            for (const arr of Object.values(live) as any[]) arr.shift();
        }
        (['load', 'cpu', 'mem', 'disk', 'net'] as ChartKey[]).forEach(k => {
            if (modeMap[k] === 'live') drawChart(k, live);
        });
    };
    loadSvc();
    return () => ws.close();
}

function viewFirewall(host: HTMLElement): () => void {
    let lastSsh: any = null;
    host.innerHTML = `<div class="card"><div class="card-title"><span>SSH 与安全开关</span><button class="btn btn-sm btn-success" id="fw-ssh-mgr">SSH 设置</button></div><div class="card-body">
        <div id="fw-ssh" style="margin-bottom:10px">加载中…</div>
        <div style="display:flex;gap:18px;align-items:center;flex-wrap:wrap">
            <label style="display:flex;align-items:center;gap:5px"><input type="checkbox" id="fw-noping"> 禁 Ping (ICMP)</label>
            <label style="display:flex;align-items:center;gap:5px"><input type="checkbox" id="fw-enable"> 启用防火墙 (ufw)</label>
            <span class="muted" id="fw-backend"></span>
        </div>
    </div></div>
    <div class="card"><div class="card-title">防火墙规则</div><div class="card-body">
        <div class="toolbar">
            <div class="toolbar-group">
                <input class="input" id="fw-port" placeholder="端口 如 8080 或 8000:8010" style="width:180px">
                <select class="select" id="fw-proto"><option value="tcp">TCP</option><option value="udp">UDP</option><option value="tcp/udp">TCP/UDP</option></select>
                <input class="input" id="fw-ps" placeholder="备注" style="width:150px">
                <button class="btn btn-success" id="fw-add">放行</button>
            </div>
        </div>
        <div class="table-wrap"><table class="ep-table">
            <thead><tr><th>端口</th><th>协议</th><th>备注</th><th>添加时间</th><th>操作</th></tr></thead>
            <tbody id="fw-tbody"></tbody>
        </table></div>
    </div></div>`;

    const load = async () => {
        const r = await api('/firewall');
        if (!r.status || !r.data) return;
        const ssh = lastSsh = r.data.ssh;
        document.getElementById('fw-ssh')!.innerHTML = `端口: <strong>${ssh.port}</strong> · 状态: <span class="badge ${ssh.active ? 'badge-ok' : 'badge-err'}">${ssh.active ? '运行中' : '未运行'}</span> · Root 登录: ${esc(ssh.root_login)} · 密码认证: ${esc(ssh.password_auth)} · 密钥认证: ${esc(ssh.pubkey_auth)}`;
        document.getElementById('fw-backend')!.textContent = `后端: ${r.data.system.backend} (${r.data.system.active ? '启用' : '未启用'})`;
        (document.getElementById('fw-noping') as HTMLInputElement).checked = !!r.data.ping_blocked;
        (document.getElementById('fw-enable') as HTMLInputElement).checked = !!r.data.system.active;
        const tbody = document.getElementById('fw-tbody')!;
        tbody.innerHTML = (r.data.rules || []).map((x: any) => `<tr>
            <td><strong>${esc(x.port)}</strong></td><td>${esc(x.protocol)}</td><td class="muted">${esc(x.ps)}</td><td class="muted">${esc(x.add_time)}</td>
            <td><a class="danger" data-del="${x.id}">删除</a></td>
        </tr>`).join('');
        tbody.querySelectorAll<HTMLElement>('[data-del]').forEach(a => {
            a.onclick = async () => {
                const rr = await api(`/firewall/${a.dataset.del}`, { method: 'DELETE' });
                toast(rr.msg, rr.status ? 'ok' : 'err');
                load();
            };
        });
    };

    document.getElementById('fw-noping')!.onchange = async e => {
        const enabled = (e.target as HTMLInputElement).checked;
        const r = await api('/firewall/ping', { method: 'POST', body: { enabled } });
        toast(r.msg, r.status ? 'ok' : 'err');
        load();
    };
    document.getElementById('fw-enable')!.onchange = async e => {
        const enabled = (e.target as HTMLInputElement).checked;
        if (!confirm(enabled ? '确定启用防火墙？请确保当前 SSH 与面板端口已放行！' : '确定停用防火墙？')) {
            (e.target as HTMLInputElement).checked = !enabled;
            return;
        }
        const r = await api('/firewall/status', { method: 'POST', body: { enabled } });
        toast(r.msg, r.status ? 'ok' : 'err');
        load();
    };

    document.getElementById('fw-ssh-mgr')!.onclick = () => {
        if (!lastSsh) return;
        showModal({
            title: 'SSH 服务管理',
            body: `<div class="form-row"><label>SSH 端口</label><div class="field"><input class="input" id="sh-port" type="number" value="${lastSsh.port}"></div></div>
                   <div class="form-row"><label>SSH 服务运行</label><div class="field"><input type="checkbox" id="sh-active" ${lastSsh.active ? 'checked' : ''}></div></div>
                   <div class="form-row"><label>允许 Root 登录</label><div class="field"><input type="checkbox" id="sh-root" ${lastSsh.root_login !== 'no' ? 'checked' : ''}></div></div>
                   <div class="form-row"><label>允许密码认证</label><div class="field"><input type="checkbox" id="sh-pwd" ${lastSsh.password_auth !== 'no' ? 'checked' : ''}></div></div>
                   <div class="form-row"><label>允许密钥认证</label><div class="field"><input type="checkbox" id="sh-key" ${lastSsh.pubkey_auth !== 'no' ? 'checked' : ''}></div></div>`,
            buttons: [
                {
                    label: '保存并生效',
                    cls: 'btn-success',
                    onClick: async (close, m) => {
                        const r = await api('/ssh', {
                            method: 'POST',
                            body: {
                                port: Number((m.querySelector('#sh-port') as HTMLInputElement).value),
                                active: (m.querySelector('#sh-active') as HTMLInputElement).checked,
                                root_login: (m.querySelector('#sh-root') as HTMLInputElement).checked,
                                password_auth: (m.querySelector('#sh-pwd') as HTMLInputElement).checked,
                                pubkey_auth: (m.querySelector('#sh-key') as HTMLInputElement).checked,
                            },
                        });
                        toast(r.msg, r.status ? 'ok' : 'err');
                        if (r.status) { close(); load(); }
                    },
                },
                { label: '取消', onClick: c => c() },
            ],
        });
    };

    document.getElementById('fw-add')!.onclick = async () => {
        const port = (document.getElementById('fw-port') as HTMLInputElement).value.trim();
        const protocol = (document.getElementById('fw-proto') as HTMLSelectElement).value;
        const ps = (document.getElementById('fw-ps') as HTMLInputElement).value.trim();
        const r = await api('/firewall', { method: 'POST', body: { port, protocol, ps } });
        toast(r.msg, r.status ? 'ok' : 'err');
        if (r.status) load();
    };
    load();
    return () => {};
}

function viewLogs(host: HTMLElement): () => void {
    let ws: WebSocket | null = null;
    let page = 1;
    const limit = 50;
    let total = 0;
    let curType = '';

    host.innerHTML = `<div class="card"><div class="card-body">
        <div class="tabs">
            <button class="tab-btn active" data-t="panel">面板日志</button>
            <button class="tab-btn" data-t="journal">系统日志 (journalctl)</button>
        </div>
        <div id="l-panel">
            <div class="toolbar">
                <div class="toolbar-group">
                    <select class="select" id="l-type"><option value="">全部类型</option></select>
                    <input class="input" id="l-search" placeholder="搜索日志" style="width:200px">
                </div>
                <div class="toolbar-group"><button class="btn" id="l-refresh">刷新</button><button class="btn btn-danger" id="l-clear">清空</button></div>
            </div>
            <div class="table-wrap"><table class="ep-table"><thead><tr><th>类型</th><th>内容</th><th>时间</th></tr></thead><tbody id="l-tbody"></tbody></table></div>
            <div class="toolbar" style="margin:10px 0 0;justify-content:space-between">
                <span class="muted" id="l-stat">共 0 条</span>
                <div class="toolbar-group">
                    <button class="btn btn-sm" id="l-prev">上一页</button>
                    <span class="muted" id="l-page">1 / 1</span>
                    <button class="btn btn-sm" id="l-next">下一页</button>
                </div>
            </div>
        </div>
        <div id="l-journal" style="display:none">
            <div class="toolbar">
                <input class="input" id="l-unit" placeholder="服务名 (如 edgepanel，留空全部)" style="width:220px">
                <button class="btn btn-success" id="l-stream">实时订阅</button>
            </div>
            <pre class="log-pre" id="l-pre"></pre>
        </div>
    </div></div>`;

    const loadPanel = async () => {
        const search = (document.getElementById('l-search') as HTMLInputElement).value;
        const r = await api('/logs', { query: { search, type: curType, page, limit } });
        const d = r.data || { items: [], total: 0, types: [] };
        total = d.total || 0;
        const sel = document.getElementById('l-type') as HTMLSelectElement;
        const prev = sel.value;
        sel.innerHTML = `<option value="">全部类型</option>` + (d.types || []).map((t: string) => `<option value="${esc(t)}">${esc(t)}</option>`).join('');
        sel.value = prev;
        document.getElementById('l-tbody')!.innerHTML = (d.items || []).map((x: any) =>
            `<tr><td><span class="badge">${esc(x.type)}</span></td><td>${esc(x.log)}</td><td class="muted">${esc(x.add_time)}</td></tr>`
        ).join('') || `<tr><td colspan="3" class="muted" style="text-align:center;padding:18px">暂无日志</td></tr>`;
        const pages = Math.max(1, Math.ceil(total / limit));
        document.getElementById('l-stat')!.textContent = `共 ${total} 条`;
        document.getElementById('l-page')!.textContent = `${page} / ${pages}`;
        (document.getElementById('l-prev') as HTMLButtonElement).disabled = page <= 1;
        (document.getElementById('l-next') as HTMLButtonElement).disabled = page >= pages;
    };

    const startJournal = () => {
        ws?.close();
        const unit = (document.getElementById('l-unit') as HTMLInputElement).value.trim();
        const pre = document.getElementById('l-pre')!;
        pre.textContent = '';
        ws = new WebSocket(wsUrl('logs', unit ? { unit } : {}));
        ws.onmessage = ev => {
            pre.textContent += ev.data + '\n';
            pre.scrollTop = pre.scrollHeight;
        };
    };

    host.querySelectorAll<HTMLButtonElement>('.tab-btn').forEach(btn => {
        btn.onclick = () => {
            host.querySelectorAll('.tab-btn').forEach(b => b.classList.remove('active'));
            btn.classList.add('active');
            const isJ = btn.dataset.t === 'journal';
            document.getElementById('l-panel')!.style.display = isJ ? 'none' : '';
            document.getElementById('l-journal')!.style.display = isJ ? '' : 'none';
            if (isJ) startJournal();
            else ws?.close();
        };
    });
    document.getElementById('l-type')!.onchange = e => {
        curType = (e.target as HTMLSelectElement).value;
        page = 1;
        loadPanel();
    };
    document.getElementById('l-prev')!.onclick = () => { if (page > 1) { page--; loadPanel(); } };
    document.getElementById('l-next')!.onclick = () => { if (page * limit < total) { page++; loadPanel(); } };
    document.getElementById('l-refresh')!.onclick = loadPanel;
    document.getElementById('l-search')!.oninput = () => { page = 1; loadPanel(); };
    document.getElementById('l-clear')!.onclick = async () => {
        if (!confirm('清空所有面板日志？')) return;
        const r = await api('/logs/clear', { method: 'POST' });
        toast(r.msg, r.status ? 'ok' : 'err');
        page = 1;
        loadPanel();
    };
    document.getElementById('l-stream')!.onclick = startJournal;
    loadPanel();
    return () => ws?.close();
}

function viewCrontab(host: HTMLElement): () => void {
    const selected = new Set<number>();
    const TYPE_LABELS: Record<string, string> = {
        toShell: 'Shell 脚本',
        toUrl: '访问 URL',
        backupSite: '备份网站',
        backupDir: '备份目录',
        rememory: '释放内存',
        logsCut: '切割日志',
    };

    host.innerHTML = `<div class="card"><div class="card-title">计划任务</div><div class="card-body">
        <div class="toolbar">
            <div class="toolbar-group">
                <button class="btn btn-success" id="c-add">添加任务</button>
                <button class="btn" id="c-refresh">刷新</button>
                <button class="btn btn-danger btn-sm" id="c-bdel" style="display:none">删除选中</button>
            </div>
        </div>
        <div class="table-wrap"><table class="ep-table">
            <thead><tr><th style="width:28px"><input type="checkbox" id="c-all"></th><th>名称</th><th>周期</th><th>状态</th><th>类型</th><th>操作</th></tr></thead>
            <tbody id="c-tbody"></tbody>
        </table></div>
    </div></div>`;

    const syncBatch = () => {
        const btn = document.getElementById('c-bdel') as HTMLButtonElement;
        btn.style.display = selected.size ? '' : 'none';
        btn.textContent = `删除选中 (${selected.size})`;
    };

    const openEditor = (job?: any) => {
        const isEdit = !!job;
        const stype = job?.stype || 'toShell';
        const bodyHtml = `
            <div class="form-row"><label>任务类型</label><div class="field"><select class="select" id="nc-stype">
                ${Object.entries(TYPE_LABELS).map(([k, v]) => `<option value="${k}" ${k === stype ? 'selected' : ''}>${v}</option>`).join('')}
            </select></div></div>
            <div class="form-row"><label>任务名称</label><div class="field"><input class="input" id="nc-name" value="${esc(job?.name || '')}"></div></div>
            <div class="form-row"><label>执行周期</label><div class="field"><select class="select" id="nc-type">
                <option value="day">每天</option><option value="day-n">每隔 N 天</option>
                <option value="hour">每小时</option><option value="hour-n">每隔 N 小时</option>
                <option value="minute-n">每隔 N 分钟</option><option value="week">每周</option><option value="month">每月</option>
            </select></div></div>
            <div class="form-row"><label>参数 (N/周/日)</label><div class="field"><input class="input" id="nc-w" value="${esc(job?.where1 || '1')}"></div></div>
            <div class="form-row"><label>时 / 分</label><div class="field"><input class="input" id="nc-h" type="number" min="0" max="23" value="${job?.where_hour ?? 4}" style="width:80px"><input class="input" id="nc-m" type="number" min="0" max="59" value="${job?.where_minute ?? 0}" style="width:80px"></div></div>
            <div class="form-row" id="nc-row-body"><label>脚本内容</label><div class="field"><textarea class="textarea" id="nc-body" placeholder="echo hello">${esc(job?.sbody || '')}</textarea></div></div>
            <div class="form-row" id="nc-row-url" style="display:none"><label>URL 地址</label><div class="field"><input class="input" id="nc-url" placeholder="https://example.com/cron" value="${esc(job?.url_address || '')}"></div></div>
            <div class="form-row" id="nc-row-save" style="display:none"><label>保留份数</label><div class="field"><input class="input" id="nc-save" type="number" min="1" max="365" value="${job?.save ?? 3}" style="width:90px"></div></div>`;

        showModal({
            title: isEdit ? `编辑计划任务 [${job.name}]` : '添加计划任务',
            body: bodyHtml,
            onMount: m => {
                (m.querySelector('#nc-type') as HTMLSelectElement).value = job?.type || 'day';
                const stEl = m.querySelector('#nc-stype') as HTMLSelectElement;
                const syncFields = () => {
                    const t = stEl.value;
                    const rowBody = m.querySelector('#nc-row-body') as HTMLElement;
                    const rowUrl = m.querySelector('#nc-row-url') as HTMLElement;
                    const rowSave = m.querySelector('#nc-row-save') as HTMLElement;
                    const lbl = rowBody.querySelector('label')!;
                    const ta = m.querySelector('#nc-body') as HTMLTextAreaElement;
                    rowUrl.style.display = t === 'toUrl' ? '' : 'none';
                    rowBody.style.display = (t === 'toUrl' || t === 'rememory') ? 'none' : '';
                    rowSave.style.display = (t === 'backupSite' || t === 'backupDir' || t === 'logsCut') ? '' : 'none';
                    if (t === 'backupSite') { lbl.textContent = '站点目录'; ta.placeholder = '留空默认 /opt/edgepanel/wwwroot'; }
                    else if (t === 'backupDir') { lbl.textContent = '备份目录'; ta.placeholder = '/opt/edgepanel/data'; }
                    else if (t === 'logsCut') { lbl.textContent = '日志目录'; ta.placeholder = '留空默认 /opt/edgepanel/wwwlogs'; }
                    else { lbl.textContent = '脚本内容'; ta.placeholder = 'echo hello'; }
                };
                stEl.onchange = syncFields;
                syncFields();
            },
            buttons: [
                {
                    label: '保存',
                    cls: 'btn-success',
                    onClick: async (close, m) => {
                        const payload = {
                            name: (m.querySelector('#nc-name') as HTMLInputElement).value,
                            type: (m.querySelector('#nc-type') as HTMLSelectElement).value,
                            where1: (m.querySelector('#nc-w') as HTMLInputElement).value,
                            hour: Number((m.querySelector('#nc-h') as HTMLInputElement).value),
                            minute: Number((m.querySelector('#nc-m') as HTMLInputElement).value),
                            stype: (m.querySelector('#nc-stype') as HTMLSelectElement).value,
                            sbody: (m.querySelector('#nc-body') as HTMLTextAreaElement).value,
                            url_address: (m.querySelector('#nc-url') as HTMLInputElement).value,
                            save: Number((m.querySelector('#nc-save') as HTMLInputElement).value) || 3,
                        };
                        const r = await api(isEdit ? `/crontab/${job.id}` : '/crontab', { method: 'POST', body: payload });
                        toast(r.msg, r.status ? 'ok' : 'err');
                        if (r.status) { close(); load(); }
                    },
                },
                { label: '取消', onClick: close => close() },
            ],
        });
    };

    const load = async () => {
        selected.clear();
        const r = await api<any[]>('/crontab');
        const tbody = document.getElementById('c-tbody')!;
        const items = r.data || [];
        const all = document.getElementById('c-all') as HTMLInputElement;
        all.checked = false;
        if (!items.length) {
            tbody.innerHTML = `<tr><td colspan="6" class="muted" style="text-align:center;padding:20px">暂无计划任务</td></tr>`;
            syncBatch();
            return;
        }
        tbody.innerHTML = items.map(c => `<tr>
            <td><input type="checkbox" class="c-chk" value="${c.id}"></td>
            <td><strong>${esc(c.name)}</strong></td>
            <td class="muted">${esc(c.type)} (${c.where_hour}:${String(c.where_minute).padStart(2, '0')})</td>
            <td><span class="badge ${c.status === 1 ? 'badge-ok' : 'badge-warn'}">${c.status === 1 ? '启用' : '停用'}</span></td>
            <td>${esc(TYPE_LABELS[c.stype] || c.stype)}</td>
            <td style="white-space:nowrap">
                <a class="btlink" data-run="${c.id}">执行</a> ·
                <a class="btlink" data-edit="${c.id}">编辑</a> ·
                <a class="btlink" data-log="${c.id}">日志</a> ·
                <a class="btlink" data-tog="${c.id}" data-st="${c.status === 1 ? 0 : 1}">${c.status === 1 ? '停用' : '启用'}</a> ·
                <a class="danger" data-del="${c.id}">删除</a>
            </td>
        </tr>`).join('');
        all.onchange = () => {
            tbody.querySelectorAll<HTMLInputElement>('.c-chk').forEach(ch => {
                ch.checked = all.checked;
                if (ch.checked) selected.add(Number(ch.value)); else selected.delete(Number(ch.value));
            });
            syncBatch();
        };
        tbody.querySelectorAll<HTMLInputElement>('.c-chk').forEach(ch => {
            ch.onchange = () => {
                if (ch.checked) selected.add(Number(ch.value)); else selected.delete(Number(ch.value));
                syncBatch();
            };
        });
        tbody.querySelectorAll<HTMLElement>('[data-run]').forEach(a => {
            a.onclick = async () => {
                const rr = await api(`/crontab/${a.dataset.run}/run`, { method: 'POST' });
                toast(rr.msg, rr.status ? 'ok' : 'err');
            };
        });
        tbody.querySelectorAll<HTMLElement>('[data-edit]').forEach(a => {
            a.onclick = () => {
                const job = items.find(x => x.id === Number(a.dataset.edit));
                if (job) openEditor(job);
            };
        });
        tbody.querySelectorAll<HTMLElement>('[data-log]').forEach(a => {
            a.onclick = async () => {
                const job = items.find(x => x.id === Number(a.dataset.log));
                const rr = await api(`/crontab/${a.dataset.log}/log`);
                if (!rr.status) return toast(rr.msg, 'err');
                showModal({
                    title: `执行日志 [${job?.name || a.dataset.log}]`,
                    wide: true,
                    body: `<small class="muted" style="display:block;margin-bottom:6px">${esc(rr.data?.path || '')}</small><pre class="log-pre" style="max-height:460px">${esc(rr.data?.data || '暂无执行日志')}</pre>`,
                    buttons: [{ label: '关闭', onClick: c => c() }],
                });
            };
        });
        tbody.querySelectorAll<HTMLElement>('[data-tog]').forEach(a => {
            a.onclick = async () => {
                const rr = await api(`/crontab/${a.dataset.tog}/toggle`, { method: 'POST', body: { status: Number(a.dataset.st) } });
                toast(rr.msg, rr.status ? 'ok' : 'err');
                load();
            };
        });
        tbody.querySelectorAll<HTMLElement>('[data-del]').forEach(a => {
            a.onclick = async () => {
                if (!confirm('删除此任务？')) return;
                const rr = await api(`/crontab/${a.dataset.del}`, { method: 'DELETE' });
                toast(rr.msg, rr.status ? 'ok' : 'err');
                load();
            };
        });
        syncBatch();
    };

    document.getElementById('c-refresh')!.onclick = load;
    document.getElementById('c-add')!.onclick = () => openEditor();
    document.getElementById('c-bdel')!.onclick = async () => {
        if (!confirm(`确定删除选中的 ${selected.size} 个任务？`)) return;
        const r = await api('/crontab/batch_delete', { method: 'POST', body: { ids: Array.from(selected) } });
        toast(r.msg, r.status ? 'ok' : 'err');
        load();
    };
    load();
    return () => {};
}

function viewSoftware(host: HTMLElement): () => void {
    host.innerHTML = `<div class="card"><div class="card-body">
        <div class="toolbar">
            <div class="tabs" style="margin:0;border:none">
                <button class="tab-btn active" data-t="installed">已安装 APT 包</button>
                <button class="tab-btn" data-t="search">搜索 APT</button>
            </div>
            <button class="btn btn-success" id="sw-update">刷新 APT 索引</button>
        </div>
        <div id="sw-apt">
            <div class="toolbar"><input class="input" id="sw-q" placeholder="输入包名关键字…" style="width:240px"><button class="btn" id="sw-go">搜索</button></div>
            <div class="table-wrap"><table class="ep-table"><thead><tr><th>包名</th><th>版本</th><th>说明</th><th>操作</th></tr></thead><tbody id="sw-tbody"></tbody></table></div>
        </div>
        <div style="margin-top:14px">
            <div style="font-weight:600;margin-bottom:6px;color:#555">实时任务输出</div>
            <pre class="log-pre" id="sw-log" style="max-height:180px">等待任务…</pre>
        </div>
    </div></div>`;

    const logEl = document.getElementById('sw-log')!;
    let mode: 'installed' | 'search' = 'installed';

    const loadApt = async () => {
        const q = (document.getElementById('sw-q') as HTMLInputElement).value;
        const ep = mode === 'search' ? '/software/search' : '/software/installed';
        const r = await api<any[]>(ep, { query: { q } });
        const tbody = document.getElementById('sw-tbody')!;
        const items = r.data || [];
        if (!items.length) {
            tbody.innerHTML = `<tr><td colspan="4" class="muted" style="text-align:center;padding:20px">${mode === 'search' ? '未找到匹配软件包（若未建立索引请先点“刷新 APT 索引”）' : '未匹配到已安装包'}</td></tr>`;
            return;
        }
        tbody.innerHTML = items.map(p => `<tr>
            <td><strong>${esc(p.name)}</strong></td>
            <td class="muted">${esc(p.version)}</td>
            <td class="muted">${esc(p.description)}</td>
            <td><a class="${p.installed ? 'danger' : 'btlink'}" data-pkg="${esc(p.name)}" data-act="${p.installed ? 'remove' : 'install'}">${p.installed ? '卸载' : '安装'}</a></td>
        </tr>`).join('');
        tbody.querySelectorAll<HTMLElement>('[data-pkg]').forEach(a => {
            a.onclick = async () => {
                const act = a.dataset.act!;
                if (act === 'remove' && !confirm(`确定卸载 ${a.dataset.pkg}？`)) return;
                logEl.textContent = '';
                const rr = await api(`/software/apt/${act}`, { method: 'POST', body: { package: a.dataset.pkg } });
                toast(rr.msg, rr.status ? 'ok' : 'err');
            };
        });
    };

    const ws = new WebSocket(wsUrl('tasks'));
    ws.onmessage = ev => {
        try {
            const evData = JSON.parse(ev.data);
            logEl.textContent += `[#${evData.task_id}] ${evData.line}\n`;
            logEl.scrollTop = logEl.scrollHeight;
            if (evData.stream === 'status' && (evData.status === 1 || evData.status === -1)) {
                loadApt();
            }
        } catch {}
    };

    host.querySelectorAll<HTMLButtonElement>('.tab-btn').forEach(btn => {
        btn.onclick = () => {
            host.querySelectorAll('.tab-btn').forEach(b => b.classList.remove('active'));
            btn.classList.add('active');
            mode = btn.dataset.t as 'installed' | 'search';
            loadApt();
        };
    });
    document.getElementById('sw-go')!.onclick = loadApt;
    document.getElementById('sw-q')!.onkeydown = e => {
        if (e.key === 'Enter') loadApt();
    };
    document.getElementById('sw-update')!.onclick = async () => {
        logEl.textContent = '';
        const r = await api('/software/apt/update', { method: 'POST' });
        toast(r.msg, r.status ? 'ok' : 'err');
    };
    loadApt();
    return () => ws.close();
}

function viewSettings(host: HTMLElement): () => void {
    host.innerHTML = `<div class="grid-2">
        <div class="card"><div class="card-title">基础与安全设置</div><div class="card-body" id="st-form">加载中…</div></div>
        <div class="card"><div class="card-title">账号、密码与时区</div><div class="card-body">
            <div class="form-row"><label>新用户名</label><div class="field"><input class="input" id="un-new" placeholder="至少 3 个字符"></div></div>
            <div class="form-row"><label></label><div class="field"><button class="btn btn-success btn-sm" id="un-save">修改用户名</button></div></div>
            <hr style="border:none;border-top:1px solid #eee;margin:14px 0">
            <div class="form-row"><label>原密码</label><div class="field"><input class="input" id="pw-old" type="password"></div></div>
            <div class="form-row"><label>新密码</label><div class="field"><input class="input" id="pw-new" type="password"></div></div>
            <div class="form-row"><label></label><div class="field"><button class="btn btn-success btn-sm" id="pw-save">修改密码</button></div></div>
            <hr style="border:none;border-top:1px solid #eee;margin:14px 0">
            <div class="form-row"><label>系统时区</label><div class="field"><select class="select" id="tz-sel" style="width:100%"><option>加载中…</option></select></div></div>
            <div class="form-row"><label></label><div class="field"><button class="btn btn-success btn-sm" id="tz-save">应用时区</button></div></div>
        </div></div>
    </div>
    <div class="card"><div class="card-title"><span>数据库备份</span><button class="btn btn-success btn-sm" id="bk-create">立即备份</button></div>
        <div class="card-body table-wrap"><table class="ep-table"><thead><tr><th>文件名</th><th>大小</th><th>时间</th><th>操作</th></tr></thead><tbody id="bk-tbody"></tbody></table></div>
    </div>`;

    const prefix = () => ((window as any).__EP_PREFIX__ || '');

    const load = async () => {
        const r = await api('/settings');
        if (r.status && r.data) {
            const s = r.data;
            (document.getElementById('un-new') as HTMLInputElement).value = s.username || '';
            const ba = s.basic_auth || { open: false, user: '', has_pass: false };
            document.getElementById('st-form')!.innerHTML = `
                <div class="form-row"><label>面板标题</label><div class="field"><input class="input" id="st-title" value="${esc(s.title)}"></div></div>
                <div class="form-row"><label>服务器 IP</label><div class="field"><input class="input" id="st-ip" value="${esc(s.server_ip || '')}" placeholder="留空自动检测"></div></div>
                <div class="form-row"><label>安全入口</label><div class="field"><input class="input" id="st-path" value="${esc(s.admin_path)}"></div></div>
                <div class="form-row"><label>未授权状态码</label><div class="field"><select class="select" id="st-ust">
                    ${['404', '403', '401', '400', '502', '503'].map(c => `<option value="${c}" ${String(s.unauthorized_status) === c ? 'selected' : ''}>${c}</option>`).join('')}
                </select></div></div>
                <div class="form-row"><label>默认建站目录</label><div class="field"><input class="input" id="st-site-path" value="${esc(s.site_path || '/opt/edgepanel/wwwroot')}"></div></div>
                <div class="form-row"><label>备份目录</label><div class="field"><input class="input" id="st-bk-path" value="${esc(s.backup_path || '/opt/edgepanel/backup')}"></div></div>
                <div class="form-row"><label>登录过期 (秒)</label><div class="field"><input class="input" id="st-exp" type="number" min="300" max="2592000" value="${s.login_expire || 86400}"></div></div>
                <div class="form-row"><label>强制安全路径</label><div class="field"><input type="checkbox" id="st-fsp" ${s.force_safe_path ? 'checked' : ''}></div></div>
                <div class="form-row"><label>单点登录</label><div class="field"><input type="checkbox" id="st-sl" ${s.single_login ? 'checked' : ''}></div></div>
                <div class="form-row"><label>文件回收站</label><div class="field"><input type="checkbox" id="st-rb" ${s.recycle_bin ? 'checked' : ''}></div></div>
                <div class="form-row"><label>调试模式</label><div class="field"><input type="checkbox" id="st-dbg" ${s.debug ? 'checked' : ''}></div></div>
                <div class="form-row"><label>BasicAuth 认证</label><div class="field"><input type="checkbox" id="st-ba-open" ${ba.open ? 'checked' : ''}> 启用</div></div>
                <div class="form-row"><label>BasicAuth 用户</label><div class="field"><input class="input" id="st-ba-user" value="${esc(ba.user || '')}"></div></div>
                <div class="form-row"><label>BasicAuth 密码</label><div class="field"><input class="input" id="st-ba-pass" type="password" placeholder="${ba.has_pass ? '已设置，留空保持不变' : '请输入密码'}"></div></div>
                <div class="form-row"><label>监听地址</label><div class="field muted">${esc(s.bind)} · v${esc(s.version)}</div></div>
                <div class="form-row"><label></label><div class="field"><button class="btn btn-success" id="st-save">保存设置</button></div></div>`;
            document.getElementById('st-save')!.onclick = async () => {
                const rr = await api('/settings', {
                    method: 'POST',
                    body: {
                        title: (document.getElementById('st-title') as HTMLInputElement).value,
                        server_ip: (document.getElementById('st-ip') as HTMLInputElement).value,
                        admin_path: (document.getElementById('st-path') as HTMLInputElement).value,
                        unauthorized_status: (document.getElementById('st-ust') as HTMLSelectElement).value,
                        site_path: (document.getElementById('st-site-path') as HTMLInputElement).value,
                        backup_path: (document.getElementById('st-bk-path') as HTMLInputElement).value,
                        login_expire: Number((document.getElementById('st-exp') as HTMLInputElement).value) || 86400,
                        force_safe_path: (document.getElementById('st-fsp') as HTMLInputElement).checked,
                        single_login: (document.getElementById('st-sl') as HTMLInputElement).checked,
                        recycle_bin: (document.getElementById('st-rb') as HTMLInputElement).checked,
                        debug: (document.getElementById('st-dbg') as HTMLInputElement).checked,
                        basic_auth: {
                            open: (document.getElementById('st-ba-open') as HTMLInputElement).checked,
                            user: (document.getElementById('st-ba-user') as HTMLInputElement).value,
                            pass: (document.getElementById('st-ba-pass') as HTMLInputElement).value,
                        },
                    },
                });
                toast(rr.msg, rr.status ? 'ok' : 'err');
                if (rr.status) load();
            };
        }
        const tzr = await api('/settings/timezone');
        if (tzr.status && tzr.data) {
            const sel = document.getElementById('tz-sel') as HTMLSelectElement;
            const list: string[] = tzr.data.list || [tzr.data.timezone];
            sel.innerHTML = list.map(t => `<option value="${esc(t)}" ${t === tzr.data.timezone ? 'selected' : ''}>${esc(t)}</option>`).join('');
        }
        const bk = await api<any[]>('/backups');
        document.getElementById('bk-tbody')!.innerHTML = (bk.data || []).map(x => `<tr>
            <td>${esc(x.name)}</td><td>${fmtBytes(x.size)}</td><td class="muted">${esc(x.add_time)}</td>
            <td style="white-space:nowrap">
                <a class="btlink" href="${prefix()}/api/v1/backups/${x.id}/download" target="_blank">下载</a> ·
                <a class="btlink" data-res="${x.id}">恢复</a> ·
                <a class="danger" data-del="${x.id}">删除</a>
            </td>
        </tr>`).join('') || `<tr><td colspan="4" class="muted" style="text-align:center;padding:16px">暂无备份</td></tr>`;
        document.querySelectorAll<HTMLElement>('#bk-tbody [data-res]').forEach(a => {
            a.onclick = async () => {
                if (!confirm('确定从此备份恢复面板数据库？当前数据库将自动备份为 panel.db.pre-restore。')) return;
                const rr = await api(`/backups/${a.dataset.res}/restore`, { method: 'POST' });
                toast(rr.msg, rr.status ? 'ok' : 'err');
            };
        });
        document.querySelectorAll<HTMLElement>('#bk-tbody [data-del]').forEach(a => {
            a.onclick = async () => {
                const rr = await api(`/backups/${a.dataset.del}`, { method: 'DELETE' });
                toast(rr.msg, rr.status ? 'ok' : 'err');
                load();
            };
        });
    };

    document.getElementById('un-save')!.onclick = async () => {
        const username = (document.getElementById('un-new') as HTMLInputElement).value.trim();
        if (!confirm(`确定将用户名修改为 ${username}？`)) return;
        const r = await api('/settings/username', { method: 'POST', body: { username } });
        toast(r.msg, r.status ? 'ok' : 'err');
    };
    document.getElementById('pw-save')!.onclick = async () => {
        const old_password = (document.getElementById('pw-old') as HTMLInputElement).value;
        const new_password = (document.getElementById('pw-new') as HTMLInputElement).value;
        const r = await api('/settings/password', { method: 'POST', body: { old_password, new_password } });
        toast(r.msg, r.status ? 'ok' : 'err');
    };
    document.getElementById('tz-save')!.onclick = async () => {
        const timezone = (document.getElementById('tz-sel') as HTMLSelectElement).value;
        const r = await api('/settings/timezone', { method: 'POST', body: { timezone } });
        toast(r.msg, r.status ? 'ok' : 'err');
    };
    document.getElementById('bk-create')!.onclick = async () => {
        const r = await api('/backups/create', { method: 'POST' });
        toast(r.msg, r.status ? 'ok' : 'err');
        if (r.status) load();
    };
    load();
    return () => {};
}

// ---------------- Bootstrap ----------------

async function renderApp() {
    cleanupFn?.();
    cleanupFn = null;

    const status = await api('/auth/status');
    if (status.data) {
        appTitle = status.data.title || 'edgepanel';
        document.title = appTitle;
        if (status.data.safe_prefix) {
            setSafePrefix(status.data.safe_prefix);
            (window as any).__EP_PREFIX__ = status.data.safe_prefix;
        }
        if (status.data.csrf_token) setCsrfToken(status.data.csrf_token);
        if (!status.data.authenticated) {
            renderLogin();
            return;
        }
    } else {
        renderLogin();
        return;
    }

    const { page, query } = currentRoute();
    renderShell(page, '');
    const host = document.getElementById('ep-page')!;
    switch (page) {
        case 'sites': cleanupFn = viewSites(host); break;
        case 'monitor': cleanupFn = viewMonitor(host); break;
        case 'firewall': cleanupFn = viewFirewall(host); break;
        case 'files': cleanupFn = viewFiles(host); break;
        case 'terminal': cleanupFn = viewTerminal(host, query); break;
        case 'logs': cleanupFn = viewLogs(host); break;
        case 'crontab': cleanupFn = viewCrontab(host); break;
        case 'software': cleanupFn = viewSoftware(host); break;
        case 'settings': cleanupFn = viewSettings(host); break;
        default: cleanupFn = viewHome(host); break;
    }
}

window.addEventListener('popstate', renderApp);
window.addEventListener('ep:unauthorized', renderLogin);
renderApp();
