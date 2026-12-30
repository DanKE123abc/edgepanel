/** Lightweight interactive SVG chart (zero external deps, replaces 1MB ECharts). */
export interface ChartOpts {
    labels?: string[];
    yMax?: number;
    emptyText?: string;
}

function escAttr(s: string): string {
    return s.replace(/&/g, '&amp;').replace(/"/g, '&quot;').replace(/</g, '&lt;').replace(/>/g, '&gt;');
}

export function renderLineChart(
    container: HTMLElement,
    series: Array<{ name: string; color: string; data: number[] }>,
    fmtY: (v: number) => string,
    opts?: ChartOpts
) {
    const w = Math.max(container.clientWidth || 460, 260);
    const h = Math.max(container.clientHeight || 220, 160);
    const padL = 62, padR = 16, padT = 16, padB = opts?.labels?.length ? 40 : 28;
    const iw = w - padL - padR;
    const ih = h - padT - padB;

    let maxVal = opts?.yMax ?? 1;
    let len = 0;
    for (const s of series) {
        if (s.data.length > len) len = s.data.length;
        if (opts?.yMax === undefined) {
            for (const v of s.data) if (v > maxVal) maxVal = v;
        }
    }
    if (opts?.yMax === undefined) maxVal *= 1.15;

    const xOf = (i: number, n: number) => padL + (n <= 1 ? iw : (i / (n - 1)) * iw);
    const yOf = (v: number) => padT + ih - (Math.max(0, v) / maxVal) * ih;

    let grid = '';
    for (let i = 0; i <= 4; i++) {
        const y = padT + (ih * i) / 4;
        const val = maxVal * (1 - i / 4);
        grid += `<line x1="${padL}" y1="${y}" x2="${w - padR}" y2="${y}" stroke="#efefef" stroke-width="1"/>`;
        grid += `<text x="${padL - 6}" y="${y + 4}" text-anchor="end" fill="#999" font-size="10">${escAttr(fmtY(val))}</text>`;
    }

    let xAxis = '';
    if (opts?.labels?.length && len > 1) {
        const ticks = Math.min(5, len);
        for (let t = 0; t < ticks; t++) {
            const idx = ticks === 1 ? 0 : Math.round((t * (len - 1)) / (ticks - 1));
            const lbl = opts.labels[idx] || '';
            const tx = xOf(idx, len);
            const anchor = t === 0 ? 'start' : t === ticks - 1 ? 'end' : 'middle';
            xAxis += `<text x="${tx.toFixed(1)}" y="${padT + ih + 14}" text-anchor="${anchor}" fill="#999" font-size="10">${escAttr(lbl)}</text>`;
        }
    }

    let paths = '';
    let legend = '';
    series.forEach((s, idx) => {
        if (s.data.length > 0) {
            const pts = s.data.map((v, i) => `${xOf(i, s.data.length).toFixed(1)},${yOf(v).toFixed(1)}`);
            const line = `M${pts.join(' L')}`;
            const area = `${line} L${xOf(s.data.length - 1, s.data.length).toFixed(1)},${padT + ih} L${padL},${padT + ih} Z`;
            paths += `<path d="${area}" fill="${s.color}" fill-opacity="0.10"/>`;
            paths += `<path d="${line}" fill="none" stroke="${s.color}" stroke-width="1.8"/>`;
        }
        const lx = padL + idx * 100;
        legend += `<rect x="${lx}" y="${h - 14}" width="10" height="4" fill="${s.color}" rx="1"/>`;
        legend += `<text x="${lx + 14}" y="${h - 9}" fill="#666" font-size="11">${escAttr(s.name)}</text>`;
    });

    const emptyMsg = len === 0 && opts?.emptyText
        ? `<text x="${padL + iw / 2}" y="${padT + ih / 2}" text-anchor="middle" fill="#999" font-size="12">${escAttr(opts.emptyText)}</text>`
        : '';

    container.style.position = 'relative';
    container.innerHTML = `<svg viewBox="0 0 ${w} ${h}" width="100%" height="${h}" style="display:block">${grid}${xAxis}${paths}${emptyMsg}${legend}<line class="ch-cross" y1="${padT}" y2="${padT + ih}" stroke="#bbb" stroke-dasharray="3,2" style="display:none"/></svg><div class="chart-tip" style="display:none"></div>`;

    if (len === 0) return;
    const svg = container.querySelector('svg')!;
    const cross = container.querySelector('.ch-cross') as SVGLineElement;
    const tip = container.querySelector('.chart-tip') as HTMLElement;

    svg.onmousemove = (e: MouseEvent) => {
        const rect = svg.getBoundingClientRect();
        const relX = ((e.clientX - rect.left) / rect.width) * w;
        const clamped = Math.max(padL, Math.min(w - padR, relX));
        const ratio = iw > 0 ? (clamped - padL) / iw : 0;
        const idx = Math.max(0, Math.min(len - 1, Math.round(ratio * (len - 1))));
        const cx = xOf(idx, len);
        cross.setAttribute('x1', cx.toFixed(1));
        cross.setAttribute('x2', cx.toFixed(1));
        cross.style.display = '';
        const head = opts?.labels?.[idx] ? `<div style="font-weight:600;margin-bottom:2px">${escAttr(opts.labels[idx])}</div>` : '';
        const rows = series.map(s => {
            const v = s.data[idx];
            return v === undefined ? '' : `<div><span style="display:inline-block;width:7px;height:7px;border-radius:50%;background:${s.color};margin-right:5px"></span>${escAttr(s.name)}: ${escAttr(fmtY(v))}</div>`;
        }).join('');
        tip.innerHTML = head + rows;
        tip.style.display = 'block';
        const leftPx = Math.min(rect.width - 150, Math.max(6, (cx / w) * rect.width + 10));
        tip.style.left = leftPx + 'px';
        tip.style.top = '10px';
    };
    svg.onmouseleave = () => {
        cross.style.display = 'none';
        tip.style.display = 'none';
    };
}

export function gaugeHtml(
    label: string,
    percent: number,
    sub: string,
    opts?: { title?: string; sub2?: string; clickable?: boolean; color?: string }
): string {
    const p = Math.max(0, Math.min(100, percent || 0));
    const r = 44;
    const c = 2 * Math.PI * r;
    const dash = (p / 100) * c;
    const color = opts?.color || (p >= 90 ? '#dd2f00' : p >= 75 ? '#e6a23c' : '#20a53a');
    const titleAttr = opts?.title ? ` title="${escAttr(opts.title)}"` : '';
    const cursor = opts?.clickable ? ' style="cursor:pointer"' : '';
    const sub2 = opts?.sub2 ? `<div class="gauge-sub2" style="color:${color}">${escAttr(opts.sub2)}</div>` : '';
    return `<div class="gauge-box"${titleAttr}${cursor}>
        <h3>${escAttr(label)}</h3>
        <div class="gauge-wrap">
            <svg class="gauge-svg" viewBox="0 0 104 104">
                <circle cx="52" cy="52" r="${r}" stroke="#eaeaea" stroke-width="8" fill="none"/>
                <circle cx="52" cy="52" r="${r}" stroke="${color}" stroke-width="8" fill="none"
                    stroke-dasharray="${dash.toFixed(1)} ${c.toFixed(1)}" stroke-linecap="round"/>
            </svg>
            <div class="gauge-val" style="color:${color}">${Math.round(p)}%</div>
        </div>
        <h4>${escAttr(sub)}</h4>
        ${sub2}
    </div>`;
}
