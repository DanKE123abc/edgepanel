export interface ApiEnvelope<T = any> {
    status: boolean;
    msg: string;
    data?: T;
}

let safePrefix = '';
let csrfToken = '';

export function setSafePrefix(prefix: string) {
    safePrefix = prefix.replace(/\/+$/, '');
}

export function getSafePrefix(): string {
    if (safePrefix) return safePrefix;
    // Infer prefix from URL when safe_path is enabled and page loaded under /<entry>/
    const parts = window.location.pathname.split('/').filter(Boolean);
    const known = new Set(['', 'sites', 'monitor', 'firewall', 'files', 'terminal', 'logs', 'crontab', 'software', 'settings', 'login']);
    if (parts.length > 0 && !known.has(parts[0])) {
        return '/' + parts[0];
    }
    return '';
}

export function setCsrfToken(tok: string) {
    if (tok) csrfToken = tok;
}

export function readCookie(name: string): string {
    const m = document.cookie.match(new RegExp('(?:^|;\\s*)' + name + '=([^;]+)'));
    return m ? decodeURIComponent(m[1]) : '';
}

export function apiUrl(path: string): string {
    return getSafePrefix() + path;
}

export function wsUrl(channel: string, params: Record<string, string | number> = {}): string {
    const proto = window.location.protocol === 'https:' ? 'wss:' : 'ws:';
    const q = new URLSearchParams({ channel });
    for (const [k, v] of Object.entries(params)) {
        if (v !== '' && v !== undefined && v !== null) q.set(k, String(v));
    }
    return `${proto}//${window.location.host}${getSafePrefix()}/ws?${q.toString()}`;
}

export async function api<T = any>(
    path: string,
    opts: { method?: string; body?: any; query?: Record<string, any> } = {}
): Promise<ApiEnvelope<T>> {
    let url = apiUrl('/api/v1' + path);
    if (opts.query) {
        const q = new URLSearchParams();
        for (const [k, v] of Object.entries(opts.query)) {
            if (v !== undefined && v !== null && v !== '') q.set(k, String(v));
        }
        const qs = q.toString();
        if (qs) url += '?' + qs;
    }

    const method = (opts.method || 'GET').toUpperCase();
    const headers: Record<string, string> = {};
    let body: BodyInit | undefined;

    if (method !== 'GET' && method !== 'HEAD') {
        const tok = csrfToken || readCookie('csrf_token');
        if (tok) headers['X-CSRF-Token'] = tok;
    }

    if (opts.body instanceof FormData) {
        body = opts.body;
    } else if (opts.body !== undefined) {
        headers['Content-Type'] = 'application/json';
        body = JSON.stringify(opts.body);
    }

    const res = await fetch(url, {
        method,
        headers,
        body,
        credentials: 'same-origin',
    });

    const json = await res.json().catch(() => ({
        status: false,
        msg: `请求失败 (${res.status})`,
    }));

    if (res.status === 401 && path !== '/auth/login' && path !== '/auth/status') {
        window.dispatchEvent(new CustomEvent('ep:unauthorized'));
    }
    return json;
}

export function toast(msg: string, kind: 'ok' | 'err' | 'warn' = 'ok') {
    const root = document.getElementById('toast-root');
    if (!root) return;
    const el = document.createElement('div');
    el.className = 'ep-toast' + (kind === 'ok' ? '' : ` ${kind}`);
    el.textContent = msg;
    root.appendChild(el);
    setTimeout(() => el.remove(), kind === 'err' ? 4000 : 2200);
}

export function esc(text: unknown): string {
    return String(text ?? '')
        .replace(/&/g, '&amp;')
        .replace(/</g, '&lt;')
        .replace(/>/g, '&gt;')
        .replace(/"/g, '&quot;')
        .replace(/'/g, '&#39;');
}

export function fmtBytes(bytes: number | null | undefined): string {
    if (bytes === null || bytes === undefined || Number.isNaN(bytes)) return '0 B';
    const units = ['B', 'KB', 'MB', 'GB', 'TB'];
    let val = Math.max(0, bytes);
    let idx = 0;
    while (val >= 1024 && idx < units.length - 1) {
        val /= 1024;
        idx++;
    }
    return `${val >= 100 || idx === 0 ? val.toFixed(0) : val.toFixed(1)} ${units[idx]}`;
}

export function fmtUptime(secs: number): string {
    const d = Math.floor(secs / 86400);
    const h = Math.floor((secs % 86400) / 3600);
    const m = Math.floor((secs % 3600) / 60);
    if (d > 0) return `${d} 天 ${h} 小时 ${m} 分钟`;
    if (h > 0) return `${h} 小时 ${m} 分钟`;
    return `${m} 分钟`;
}

export function fmtTime(ts: number): string {
    if (!ts) return '-';
    return new Date(ts * 1000).toLocaleString('zh-CN', { hour12: false });
}

export function showModal(opts: {
    title: string;
    body: string | HTMLElement;
    wide?: boolean;
    buttons?: Array<{ label: string; cls?: string; onClick: (close: () => void, modal: HTMLElement) => void }>;
    onClose?: () => void;
    onMount?: (bodyEl: HTMLElement, close: () => void) => void;
    bodyClass?: string;
}): () => void {
    const root = document.getElementById('modal-root')!;
    const backdrop = document.createElement('div');
    backdrop.className = 'ep-modal-backdrop';

    const modal = document.createElement('div');
    modal.className = 'ep-modal' + (opts.wide ? ' wide' : '');

    const head = document.createElement('div');
    head.className = 'ep-modal-head';
    head.innerHTML = `<span>${esc(opts.title)}</span><a class="muted" data-close="1" style="font-size:18px;line-height:1">×</a>`;

    const body = document.createElement('div');
    body.className = 'ep-modal-body' + (opts.bodyClass ? ` ${opts.bodyClass}` : '');
    if (typeof opts.body === 'string') {
        body.innerHTML = opts.body;
    } else {
        body.appendChild(opts.body);
    }

    modal.appendChild(head);
    modal.appendChild(body);

    const close = () => {
        if (!backdrop.isConnected) return;
        opts.onClose?.();
        backdrop.remove();
    };

    if (opts.buttons && opts.buttons.length > 0) {
        const foot = document.createElement('div');
        foot.className = 'ep-modal-foot';
        for (const b of opts.buttons) {
            const btn = document.createElement('button');
            btn.type = 'button';
            btn.className = 'btn ' + (b.cls || '');
            btn.textContent = b.label;
            btn.onclick = () => b.onClick(close, modal);
            foot.appendChild(btn);
        }
        modal.appendChild(foot);
    }

    head.querySelector('[data-close]')?.addEventListener('click', close);
    backdrop.appendChild(modal);
    root.appendChild(backdrop);
    opts.onMount?.(body, close);
    return close;
}
