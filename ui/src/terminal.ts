import { Terminal } from '@xterm/xterm';
import { FitAddon } from '@xterm/addon-fit';
import '@xterm/xterm/css/xterm.css';

export interface TermInstance {
    dispose: () => void;
    fit: () => void;
    focus: () => void;
    setFontSize: (size: number) => void;
    clear: () => void;
    copySelection: () => Promise<boolean>;
}

(window as any).__EP_MOUNT_TERM__ = (opts: {
    container: HTMLElement;
    wsUrl: string;
    fontSize: number;
    onState: (state: 'connecting' | 'connected' | 'disconnected' | 'error', msg?: string) => void;
}): TermInstance => {
    const fitAddon = new FitAddon();
    const term = new Terminal({
        cursorBlink: true,
        fontSize: opts.fontSize,
        fontFamily: 'Consolas, "SFMono-Regular", Menlo, Monaco, monospace',
        scrollback: 5000,
        theme: {
            background: '#11161d',
            foreground: '#e6edf3',
            cursor: '#3fb950',
            selectionBackground: 'rgba(56, 139, 253, 0.35)',
        },
    });
    term.loadAddon(fitAddon);
    term.open(opts.container);
    try {
        fitAddon.fit();
    } catch {}

    let ws: WebSocket | null = null;
    let disposed = false;

    const sendJson = (obj: unknown) => {
        if (ws && ws.readyState === WebSocket.OPEN) {
            ws.send(JSON.stringify(obj));
        }
    };

    const connect = () => {
        opts.onState('connecting');
        const url = new URL(opts.wsUrl);
        url.searchParams.set('cols', String(term.cols || 80));
        url.searchParams.set('rows', String(term.rows || 24));
        ws = new WebSocket(url.toString());

        ws.onmessage = ev => {
            try {
                const msg = JSON.parse(ev.data);
                if (msg.type === 'ready') {
                    opts.onState('connected');
                    term.focus();
                } else if (msg.type === 'output') {
                    term.write(msg.data);
                } else if (msg.type === 'exit') {
                    opts.onState('disconnected', '会话已结束');
                    term.write('\r\n\x1b[33m[终端会话已结束]\x1b[0m\r\n');
                } else if (msg.type === 'error') {
                    opts.onState('error', msg.msg);
                    term.write(`\r\n\x1b[31m${msg.msg}\x1b[0m\r\n`);
                }
            } catch {
                term.write(ev.data);
            }
        };
        ws.onerror = () => {
            if (!disposed) opts.onState('error', 'WebSocket 连接失败');
        };
        ws.onclose = () => {
            if (!disposed) opts.onState('disconnected');
        };
    };

    term.onData(data => sendJson({ type: 'input', data }));
    term.attachCustomKeyEventHandler(ev => {
        if (ev.type === 'keydown' && ev.ctrlKey && ev.shiftKey && ev.key.toLowerCase() === 'c') {
            const sel = term.getSelection();
            if (sel) navigator.clipboard?.writeText(sel).catch(() => {});
            return false;
        }
        return true;
    });

    const fit = () => {
        if (disposed) return;
        try {
            fitAddon.fit();
            sendJson({ type: 'resize', cols: term.cols, rows: term.rows });
        } catch {}
    };

    const observer = typeof ResizeObserver === 'function' ? new ResizeObserver(fit) : null;
    observer?.observe(opts.container);
    connect();

    return {
        fit,
        focus: () => term.focus(),
        clear: () => {
            term.clear();
            term.focus();
        },
        setFontSize: (size: number) => {
            term.options.fontSize = size;
            fit();
        },
        copySelection: async () => {
            const sel = term.getSelection();
            if (!sel) return false;
            try {
                await navigator.clipboard.writeText(sel);
                return true;
            } catch {
                return false;
            }
        },
        dispose: () => {
            disposed = true;
            observer?.disconnect();
            if (ws) {
                try {
                    sendJson({ type: 'close' });
                    ws.close();
                } catch {}
            }
            term.dispose();
        },
    };
};
