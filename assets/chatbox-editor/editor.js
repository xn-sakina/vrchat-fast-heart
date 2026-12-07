import { editor, languages, MarkerSeverity, Range, Uri } from "monaco-editor";
import { getJavaScriptWorker, javascriptDefaults } from "monaco-editor/language/typescript/monaco.contribution.js";
import { language } from "monaco-editor/languages/definitions/javascript/javascript.js";
import { installClipboard } from "./clipboard.js";
import { defineGitHubThemes } from "./github-theme.js";

const { code, dark, enabled, macOS } = JSON.parse(document.querySelector("#settings").textContent);
const container = document.querySelector("#editor");
const liveDiagnostics = "chatbox-live-javascript";
const saveDiagnostics = "chatbox-save-syntax";
window.MonacoEnvironment = {
  getWorker(_id, label) {
    const file = label === "javascript" || label === "typescript"
      ? "/typescript.worker.js"
      : "/editor.worker.js";
    return new Worker(new URL(file, document.baseURI), { name: label });
  },
};

// Use the language service directly for a shorter, versioned syntax check.
// QuickJS separately validates the whole script when the user saves.
javascriptDefaults.setModeConfiguration({
  ...javascriptDefaults.modeConfiguration,
  diagnostics: false,
});
javascriptDefaults.setCompilerOptions({
  ...javascriptDefaults.getCompilerOptions(),
  checkJs: true,
});
languages.setMonarchTokensProvider("javascript", {
  ...language,
  tokenizer: {
    ...language.tokenizer,
    jsdoc: [
      [/\*\//, "comment.doc", "@pop"],
      [/(@[\w-]+)([ \t]+)(\{)/, [
        "keyword.doc", "comment.doc", { token: "delimiter.doc", next: "@jsdocType" },
      ]],
      [/@[\w-]+/, "keyword.doc"],
      [/[^@*/]+|./, "comment.doc"],
    ],
    jsdocType: [
      [/\*\//, "comment.doc", "@popall"],
      [/\{/, "delimiter.doc", "@push"],
      [/\}/, "delimiter.doc", "@pop"],
      [/[\w$]+/, "type.identifier.doc"],
      [/[|&<>\[\]?!,:.=*()]/, "delimiter.doc"],
      [/./, "comment.doc"],
    ],
  },
});
defineGitHubThemes();

const model = editor.createModel(code, "javascript", Uri.file("/chatbox.js"));
// Reserve a digit of space before the widest line number at every file size.
const lineNumberWidth = () => String(model.getLineCount()).length + 1;
let lineNumbersMinChars = lineNumberWidth();
const view = editor.create(container, {
  model,
  theme: dark ? "github-dark-dimmed" : "github-light",
  automaticLayout: true,
  readOnly: !enabled,
  renderValidationDecorations: "on",
  wordWrap: "off",
  lineNumbersMinChars,
  lineDecorationsWidth: 6,
  minimap: { enabled: false },
  stickyScroll: { enabled: false },
  scrollBeyondLastLine: false,
  fontFamily: "ui-monospace, Menlo, Consolas, monospace",
  fontSize: 13,
  lineHeight: 20,
  padding: { top: 8, bottom: 8 },
  copyWithSyntaxHighlighting: false,
  find: { globalFindClipboard: false },
});

const completeClipboard = installClipboard(container, view, model, macOS);

let diagnosticTimer;
function scheduleDiagnostics() {
  clearTimeout(diagnosticTimer);
  diagnosticTimer = setTimeout(async () => {
    const version = model.getVersionId();
    try {
      const getWorker = await getJavaScriptWorker();
      const worker = await getWorker(model.uri);
      const uri = model.uri.toString();
      const syntax = await worker.getSyntacticDiagnostics(uri);
      if (model.getVersionId() !== version) return;
      const problems = syntax.length ? syntax : await worker.getSemanticDiagnostics(uri);
      if (model.getVersionId() !== version) return;

      const markers = problems.map(({ start = 0, length = 0, messageText }) => ({
        ...Range.fromPositions(model.getPositionAt(start), model.getPositionAt(start + length)),
        message: diagnosticMessage(messageText),
        severity: MarkerSeverity.Error,
      }));
      editor.setModelMarkers(model, liveDiagnostics, markers);
    } catch (error) {
      console.error("Could not check JavaScript", error);
    }
  }, 120);
}

function diagnosticMessage(message) {
  if (typeof message === "string") return message;
  return [message.messageText, ...(message.next ?? []).map(diagnosticMessage)].join("\n");
}

let pendingReveal;
function revealDiagnostic() {
  if (!pendingReveal || view.getLayoutInfo().height === 0) return;
  const range = pendingReveal;
  pendingReveal = undefined;
  view.setPosition(range.getStartPosition());
  view.revealRangeInCenter(range);
  view.focus();
}

view.onDidLayoutChange(revealDiagnostic);
model.onDidChangeContent(() => {
  const width = lineNumberWidth();
  if (lineNumbersMinChars !== width) {
    lineNumbersMinChars = width;
    view.updateOptions({ lineNumbersMinChars });
  }
  pendingReveal = undefined;
  editor.setModelMarkers(model, saveDiagnostics, []);
  scheduleDiagnostics();
});

window.chatboxEditor = {
  completeClipboard,
  read() {
    return model.getValue();
  },
  focus() {
    view.focus();
  },
  setEnabled(value) {
    view.updateOptions({ readOnly: !value });
  },
  showSyntaxError({ line, column, message }) {
    // The QuickJS wrapper can report EOF on a line past the end of the script.
    let lineNumber = Math.min(line, model.getLineCount());
    while (lineNumber > 1 && !model.getLineContent(lineNumber).trim()) lineNumber--;
    const lastColumn = model.getLineLastNonWhitespaceColumn(lineNumber);
    const maxStart = Math.max(1, lastColumn - 1);
    const start = Math.min(column ?? model.getLineFirstNonWhitespaceColumn(lineNumber), maxStart);
    const startColumn = Math.max(1, start);
    const word = column === null ? null :
      model.getWordAtPosition({ lineNumber, column: startColumn });
    const endColumn = column === null ? Math.max(startColumn, lastColumn) :
      Math.min(startColumn + 1, model.getLineMaxColumn(lineNumber));
    const range = new Range(
      lineNumber,
      word?.startColumn ?? startColumn,
      lineNumber,
      word?.endColumn ?? endColumn,
    );
    editor.setModelMarkers(model, saveDiagnostics, [{ ...range, message, severity: MarkerSeverity.Error }]);
    pendingReveal = range;
    revealDiagnostic();
  },
};

scheduleDiagnostics();
window.ipc?.postMessage("ready");
