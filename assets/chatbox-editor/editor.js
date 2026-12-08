import * as monaco from "monaco-editor";
import { createHighlighterCore } from "@shikijs/core";
import { createOnigurumaEngine } from "@shikijs/engine-oniguruma";
import onigurumaWasm from "oniguruma.wasm";
import javascript from "@shikijs/langs/javascript";
import githubDarkDimmed from "@shikijs/themes/github-dark-dimmed";
import githubLight from "@shikijs/themes/github-light";
import { shikiToMonaco } from "@shikijs/monaco";
import { getJavaScriptWorker, javascriptDefaults } from "monaco-editor/language/typescript/monaco.contribution.js";
import { installClipboard } from "./clipboard.js";
import { installNavigationInput } from "./navigation-input.js";
import oscApi from "./osc-api.d.ts";

const { editor, MarkerSeverity, Range, Uri } = monaco;
const { macOS, ipcToken, maxCodeBytes, maxClipboardBytes, clipboardQueueSize } =
  JSON.parse(document.querySelector("#settings").textContent);
function sendToEditorHost(request) {
  window.ipc?.postMessage(JSON.stringify({ token: ipcToken, request }));
}
const root = document.querySelector("#editor");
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
javascriptDefaults.addExtraLib(oscApi, "inmemory://chatbox/osc-api.d.ts");
let session;
let textMateReady = false;
createHighlighterCore({
  engine: createOnigurumaEngine(onigurumaWasm.buffer),
  langs: [javascript],
  themes: [githubLight, githubDarkDimmed],
}).then((highlighter) => {
  shikiToMonaco(highlighter, monaco);
  textMateReady = true;
  if (session) editor.setTheme(session.theme());
}).catch((error) => console.error("Could not load TextMate highlighting", error));

function diagnosticMessage(message) {
  if (typeof message === "string") return message;
  return [message.messageText, ...(message.next ?? []).map(diagnosticMessage)].join("\n");
}

function openSession({ id, code, tooLong, enabled, dark }) {
  const container = document.createElement("div");
  container.style.height = "100%";
  root.append(container);
  const input = new AbortController();
  const theme = () => textMateReady ? (dark ? "github-dark-dimmed" : "github-light") :
    (dark ? "vs-dark" : "vs");
  const model = editor.createModel(code, "javascript", Uri.parse("inmemory://chatbox/chatbox.js"));
  // Keep Shiki's bracket colors, including those in JSDoc type expressions.
  model.updateOptions({
    bracketColorizationOptions: {
      ...model.getOptions().bracketPairColorizationOptions,
      enabled: false,
    },
  });
  // Reserve a digit of space before the widest line number at every file size.
  const lineNumberWidth = () => String(model.getLineCount()).length + 1;
  let lineNumbersMinChars = lineNumberWidth();
  const view = editor.create(container, {
    model,
    theme: theme(),
    automaticLayout: true,
    readOnly: !enabled,
    renderValidationDecorations: "on",
    wordWrap: "off",
    lineNumbersMinChars,
    lineDecorationsWidth: 9,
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

  const completeClipboard = installClipboard(container, view, model, {
    macOS,
    maxBytes: maxClipboardBytes,
    queueSize: clipboardQueueSize,
    signal: input.signal,
    send: (operation) => sendToEditorHost({ type: "clipboard", session: id, operation }),
  });
  installNavigationInput(container, view, input.signal);

  const encoder = new TextEncoder();
  let acceptedCode = code;
  let rejectedEdit = tooLong;
  let undoUnits = 0;
  let resettingModel = false;
  let diagnosticTimer;
  let diagnosing = false;
  let queuedDiagnostic = false;

  function read() {
    return rejectedEdit ? { tooLong: true } : { code: acceptedCode };
  }

  function resetModel(text) {
    const selections = view.getSelections();
    resettingModel = true;
    try {
      // setValue releases Monaco's undo and redo history for this model.
      model.setValue(text);
      if (selections?.length) view.setSelections(selections);
      undoUnits = 0;
    } finally {
      resettingModel = false;
    }
  }

  function scheduleDiagnostics() {
    clearTimeout(diagnosticTimer);
    diagnosticTimer = setTimeout(checkDiagnostics, 120);
  }

  async function checkDiagnostics() {
    if (diagnosing) {
      queuedDiagnostic = true;
      return;
    }

    if (read().tooLong) {
      editor.setModelMarkers(model, liveDiagnostics, []);
      return;
    }
    const version = model.getVersionId();
    const isCurrent = () => !model.isDisposed() && model.getVersionId() === version;
    diagnosing = true;
    try {
      const getWorker = await getJavaScriptWorker();
      if (!isCurrent()) return;
      const worker = await getWorker(model.uri);
      if (!isCurrent()) return;
      const uri = model.uri.toString();
      const syntax = await worker.getSyntacticDiagnostics(uri);
      if (!isCurrent()) return;
      const problems = syntax.length ? syntax : await worker.getSemanticDiagnostics(uri);
      if (!isCurrent()) return;

      const markers = problems.slice(0, 100).map(({ start = 0, length = 0, messageText }) => ({
        ...Range.fromPositions(model.getPositionAt(start), model.getPositionAt(start + length)),
        message: diagnosticMessage(messageText),
        severity: MarkerSeverity.Error,
      }));
      editor.setModelMarkers(model, liveDiagnostics, markers);
    } catch (error) {
      if (!model.isDisposed()) console.error("Could not check JavaScript", error);
    } finally {
      diagnosing = false;
      if (queuedDiagnostic && !model.isDisposed()) {
        queuedDiagnostic = false;
        scheduleDiagnostics();
      }
    }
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

  const layoutChanged = view.onDidLayoutChange(revealDiagnostic);
  function showLengthError() {
    editor.setModelMarkers(model, saveDiagnostics, rejectedEdit ? [{
      ...new Range(1, 1, 1, 1),
      message: `JavaScript source exceeds ${maxCodeBytes / 1024} KiB.`,
      severity: MarkerSeverity.Error,
    }] : []);
  }
  const contentChanged = model.onDidChangeContent((event) => {
    if (resettingModel) return;
    const text = model.getValueLength() <= maxCodeBytes ? model.getValue() : null;
    rejectedEdit = text === null || encoder.encode(text).byteLength > maxCodeBytes;
    if (rejectedEdit) {
      resetModel(acceptedCode);
    } else {
      acceptedCode = text;
      for (const change of event.changes) {
        undoUnits += change.rangeLength + change.text.length + 32;
      }
      if (undoUnits > maxCodeBytes * 16) resetModel(acceptedCode);
    }
    const width = lineNumberWidth();
    if (lineNumbersMinChars !== width) {
      lineNumbersMinChars = width;
      view.updateOptions({ lineNumbersMinChars });
    }
    pendingReveal = undefined;
    showLengthError();
    scheduleDiagnostics();
  });

  showLengthError();
  scheduleDiagnostics();
  return {
    id,
    theme,
    completeClipboard,
    read,
    focus: () => view.focus(),
    setEnabled: (value) => view.updateOptions({ readOnly: !value }),
    dispose() {
      input.abort();
      clearTimeout(diagnosticTimer);
      layoutChanged.dispose();
      contentChanged.dispose();
      editor.setModelMarkers(model, liveDiagnostics, []);
      editor.setModelMarkers(model, saveDiagnostics, []);
      view.dispose();
      model.dispose();
      container.remove();
      // Monaco can start the language worker for editor features before live
      // diagnostics run. Reset its project when the last model is closed.
      javascriptDefaults.setCompilerOptions(javascriptDefaults.getCompilerOptions());
    },
    showSyntaxError({ line, column, message }) {
      // QuickJS can report EOF on a line past the end of the script.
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
}

window.chatboxEditor = {
  open(settings) {
    session?.dispose();
    session = undefined;
    session = openSession(settings);
  },
  close(id) {
    if (session?.id !== id) return;
    session.dispose();
    session = undefined;
  },
  completeClipboard(id, request, result) {
    if (session?.id === id) session.completeClipboard(request, result);
  },
  read(id) {
    return session?.id === id ? session.read() : null;
  },
  focus(id) {
    if (session?.id === id) session.focus();
  },
  setEnabled(id, enabled) {
    if (session?.id === id) session.setEnabled(enabled);
  },
  showSyntaxError(id, diagnostic) {
    if (session?.id === id) session.showSyntaxError(diagnostic);
  },
};
sendToEditorHost({ type: "ready" });
