import { editor, languages, MarkerSeverity, Range, Uri } from "monaco-editor";
import { javascriptDefaults } from "monaco-editor/language/typescript/monaco.contribution.js";
import { language } from "monaco-editor/languages/definitions/javascript/javascript.js";
import { defineGitHubThemes } from "./github-theme.js";
import { installMacInput } from "./macos-input.js";

const { code, dark, enabled, macOS } = JSON.parse(document.querySelector("#settings").textContent);
const container = document.querySelector("#editor");
const diagnostics = "chatbox-syntax";
const workerUrls = new Map();

window.MonacoEnvironment = {
  async getWorker(_id, label) {
    // WKWebView does not load Worker scripts directly from a custom URL scheme.
    const file = label === "javascript" || label === "typescript"
      ? "/typescript.worker.js"
      : "/editor.worker.js";
    if (!workerUrls.has(file)) {
      workerUrls.set(file, fetch(file).then(async (response) => {
        if (!response.ok) throw new Error(`Could not load ${file}: ${response.status}`);
        return URL.createObjectURL(new Blob([await response.text()], { type: "text/javascript" }));
      }));
    }
    return new Worker(await workerUrls.get(file), { name: label });
  },
};

// QuickJS validates the stored script on open and the draft on save.
// Monaco's language service remains available for completions and navigation.
javascriptDefaults.setModeConfiguration({
  ...javascriptDefaults.modeConfiguration,
  diagnostics: false,
});
languages.setMonarchTokensProvider("javascript", language);
defineGitHubThemes();

const model = editor.createModel(code, "javascript", Uri.file("/chatbox.js"));
const view = editor.create(container, {
  model,
  theme: dark ? "github-dark-dimmed" : "github-light",
  automaticLayout: true,
  readOnly: !enabled,
  renderValidationDecorations: "on",
  editContext: false,
  wordWrap: "off",
  lineNumbersMinChars: 2,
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

const macInput = macOS && installMacInput(container, view, model);

let pendingReveal;
let diagnosedValue;
function revealDiagnostic() {
  if (!pendingReveal || view.getLayoutInfo().height === 0) return;
  const { range, focus } = pendingReveal;
  pendingReveal = undefined;
  if (focus) {
    view.setPosition(range.getStartPosition());
    view.revealRangeInCenter(range);
    view.focus();
  } else {
    view.revealRangeInCenterIfOutsideViewport(range);
  }
}

view.onDidLayoutChange(revealDiagnostic);
model.onDidChangeContent(() => {
  if (diagnosedValue === undefined || model.getValue() === diagnosedValue) return;
  diagnosedValue = undefined;
  pendingReveal = undefined;
  editor.setModelMarkers(model, diagnostics, []);
});

window.chatboxEditor = {
  ...macInput,
  read() {
    return model.getValue();
  },
  focus() {
    view.focus();
  },
  find() {
    view.getAction("actions.find").run();
  },
  setEnabled(value) {
    view.updateOptions({ readOnly: !value });
  },
  showSyntaxError({ line, column, message }, focus) {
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
    diagnosedValue = model.getValue();
    editor.setModelMarkers(model, diagnostics, [{ ...range, message, severity: MarkerSeverity.Error }]);
    pendingReveal = { range, focus };
    revealDiagnostic();
    return true;
  },
};

window.ipc?.postMessage("ready");
