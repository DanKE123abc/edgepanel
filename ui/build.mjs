import { build } from 'esbuild';
import { copyFile, mkdir, readdir, readFile, rm, writeFile } from 'node:fs/promises';
import { join } from 'node:path';
import { gzipSync, brotliCompressSync, constants } from 'node:zlib';

const outdir = 'dist/assets';
await rm('dist', { recursive: true, force: true });
await mkdir(outdir, { recursive: true });

const languages = 'javascript typescript html css scss python shell yaml ini xml sql php go rust cpp java markdown dockerfile lua ruby powershell'.split(' ');

const common = {
    bundle: true,
    minify: true,
    target: 'es2020',
    outdir,
    loader: { '.ttf': 'file' },
    legalComments: 'eof',
    logLevel: 'info',
};

// Main SPA + WebSocket xterm + Monaco worker
await build({
    ...common,
    entryPoints: {
        app: 'src/main.ts',
        terminal: 'src/terminal.ts',
        'editor.worker': 'monaco-editor/esm/vs/editor/editor.worker.js',
    },
});

// Lazy-loaded Monaco Editor bundle
await build({
    ...common,
    stdin: {
        resolveDir: process.cwd(),
        contents: [
            ...languages.map(lang => `import 'monaco-editor/esm/vs/basic-languages/${lang}/${lang}.contribution.js';`),
            "import './src/editor.ts';",
        ].join('\n'),
    },
    entryNames: 'editor',
});

// Copy licenses
for (const pkg of ['monaco-editor', '@xterm/xterm', '@xterm/addon-fit']) {
    await copyFile(`node_modules/${pkg}/LICENSE`, `${outdir}/${pkg.split('/').pop()}.LICENSE.txt`);
}
await copyFile('node_modules/monaco-editor/ThirdPartyNotices.txt', `${outdir}/monaco.NOTICES.txt`);
// Panel mark / favicon (served from assets so it follows the panel's safe path prefix).
await copyFile('favicon.svg', `${outdir}/favicon.svg`);

// Copy index.html with version stamp derived from build time
const ver = Date.now().toString(36);
let html = await readFile('index.html', 'utf8');
html = html.replaceAll('__VER__', ver);
await writeFile('dist/index.html', html, 'utf8');

// Precompress .js/.css/.html for low-CPU static serving
async function precompressDir(dir) {
    for (const entry of await readdir(dir, { withFileTypes: true })) {
        const full = join(dir, entry.name);
        if (entry.isDirectory()) {
            await precompressDir(full);
            continue;
        }
        if (!/\.(js|css|html|svg)$/.test(entry.name)) continue;
        const buf = await readFile(full);
        if (buf.length < 512) continue;
        await writeFile(`${full}.gz`, gzipSync(buf, { level: 9 }));
        await writeFile(
            `${full}.br`,
            brotliCompressSync(buf, {
                params: { [constants.BROTLI_PARAM_QUALITY]: 6 },
            })
        );
    }
}
await precompressDir('dist');
console.log('UI build + precompress complete, ver=' + ver);
