import { editor } from "monaco-editor/editor/editor.api.js";

// Palette from GitHub Light Default and GitHub Dark Dimmed.
// https://github.com/primer/github-vscode-theme
const palettes = {
  "github-light": {
    base: "vs",
    background: "#ffffff", foreground: "#1f2328", muted: "#59636e",
    subtle: "#f6f8fa", border: "#d1d9e0", selection: "#0969da33",
    keyword: "#cf222e", string: "#0a3069", number: "#0550ae", name: "#6639ba",
    error: "#cf222e", match: "#bf870055", word: "#0969da28", scrollbar: "#8c959f66",
  },
  "github-dark-dimmed": {
    base: "vs-dark",
    background: "#22272e", foreground: "#adbac7", muted: "#768390",
    subtle: "#2d333b", border: "#444c56", selection: "#539bf53d",
    keyword: "#f47067", string: "#96d0ff", number: "#6cb6ff", name: "#dcbdfb",
    error: "#f47067", match: "#c6902666", word: "#539bf533", scrollbar: "#76839066",
  },
};

export function defineGitHubThemes() {
  for (const [name, palette] of Object.entries(palettes)) {
    editor.defineTheme(name, {
      base: palette.base,
      inherit: true,
      rules: [
        { token: "comment", foreground: palette.muted.slice(1) },
        { token: "keyword", foreground: palette.keyword.slice(1) },
        { token: "string", foreground: palette.string.slice(1) },
        { token: "number", foreground: palette.number.slice(1) },
        { token: "regexp", foreground: palette.string.slice(1) },
        { token: "type.identifier", foreground: palette.name.slice(1) },
        { token: "delimiter.doc", foreground: palette.name.slice(1) },
      ],
      colors: {
        "editor.background": palette.background,
        "editor.foreground": palette.foreground,
        "editorGutter.background": palette.background,
        "editorLineNumber.foreground": palette.muted,
        "editorLineNumber.activeForeground": palette.foreground,
        "editor.lineHighlightBackground": palette.subtle,
        "editor.selectionBackground": palette.selection,
        "editor.selectionHighlightBackground": palette.word,
        "editor.wordHighlightBackground": palette.word,
        "editor.wordHighlightStrongBackground": palette.word,
        "editor.findMatchBackground": palette.match,
        "editor.findMatchHighlightBackground": palette.match,
        "editorError.foreground": palette.error,
        "editorWidget.background": palette.subtle,
        "editorWidget.foreground": palette.foreground,
        "editorWidget.border": palette.border,
        "editorHoverWidget.background": palette.subtle,
        "editorHoverWidget.border": palette.border,
        "editorSuggestWidget.background": palette.subtle,
        "editorSuggestWidget.border": palette.border,
        "input.background": palette.background,
        "input.foreground": palette.foreground,
        "input.border": palette.border,
        "scrollbarSlider.background": palette.scrollbar,
      },
    });
  }
}
