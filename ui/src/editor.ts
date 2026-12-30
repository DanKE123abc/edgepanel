import * as monaco from 'monaco-editor/esm/vs/editor/editor.api.js';
import 'monaco-editor/esm/vs/editor/contrib/find/browser/findController.js';
import 'monaco-editor/esm/vs/editor/contrib/bracketMatching/browser/bracketMatching.js';
import 'monaco-editor/esm/vs/editor/contrib/linesOperations/browser/linesOperations.js';
import 'monaco-editor/esm/vs/editor/contrib/comment/browser/comment.js';
import 'monaco-editor/esm/vs/editor/contrib/folding/browser/folding.js';
import 'monaco-editor/esm/vs/editor/contrib/wordHighlighter/browser/wordHighlighter.js';
import 'monaco-editor/esm/vs/editor/contrib/contextmenu/browser/contextmenu.js';
import 'monaco-editor/esm/vs/editor/contrib/clipboard/browser/clipboard.js';

const getPrefix = () => (window as any).__EP_PREFIX__ || '';
(self as any).MonacoEnvironment = {
    getWorker: () => new Worker(`${getPrefix()}/assets/editor.worker.js`),
};

monaco.languages.register({ id: 'json', extensions: ['.json', '.jsonc'] });
monaco.languages.setMonarchTokensProvider('json', {
    tokenizer: {
        root: [
            [/"(?:[^"\\]|\\.)*"(?=\s*:)/, 'key'],
            [/"(?:[^"\\]|\\.)*"/, 'string'],
            [/-?\d+(?:\.\d+)?(?:[eE][+-]?\d+)?/, 'number'],
            [/\b(?:true|false|null)\b/, 'keyword'],
        ],
    },
});

export function detectLanguage(path: string): string {
    const name = (path.split(/[\\/]/).pop() || '').toLowerCase();
    const ext = '.' + (name.split('.').pop() || '');
    if (['.conf', '.cfg', '.env', '.service', '.timer', '.socket'].includes(ext)) return 'ini';
    if (['.bashrc', '.profile', '.zshrc'].includes(ext)) return 'shell';
    return (
        monaco.languages
            .getLanguages()
            .find(l => l.extensions?.includes(ext) || l.filenames?.some(n => n.toLowerCase() === name))
            ?.id || 'plaintext'
    );
}

export interface MountEditorOptions {
    container: HTMLElement;
    value: string;
    path: string;
    onSave?: () => void;
}

(window as any).__EP_MOUNT_MONACO__ = (opts: MountEditorOptions) => {
    const editor = monaco.editor.create(opts.container, {
        value: opts.value,
        language: detectLanguage(opts.path),
        automaticLayout: true,
        fontSize: 14,
        scrollBeyondLastLine: false,
        minimap: { enabled: false },
        unicodeHighlight: { nonBasicASCII: false, ambiguousCharacters: false },
        fontFamily: 'Consolas, "SFMono-Regular", Menlo, monospace',
        theme: 'vs',
        fixedOverflowWidgets: true,
    });
    if (opts.onSave) {
        editor.addCommand(monaco.KeyMod.CtrlCmd | monaco.KeyCode.KeyS, opts.onSave);
    }
    editor.focus();
    return {
        getValue: () => editor.getValue(),
        setValue: (v: string) => editor.setValue(v),
        isDirty: (savedVer: number) => editor.getModel()?.getAlternativeVersionId() !== savedVer,
        versionId: () => editor.getModel()?.getAlternativeVersionId() ?? 0,
        revealEnd: () => {
            const m = editor.getModel();
            if (m) editor.revealLine(m.getLineCount());
        },
        dispose: () => {
            const m = editor.getModel();
            editor.dispose();
            m?.dispose();
        },
    };
};
