import { javascript } from "@codemirror/lang-javascript";
import { linter, setDiagnostics, setDiagnosticsEffect } from "@codemirror/lint";
import { Compartment, EditorState } from "@codemirror/state";
import { oneDark } from "@codemirror/theme-one-dark";
import { openSearchPanel } from "@codemirror/search";
import { basicSetup, EditorView } from "codemirror";

const { code, dark, enabled } = JSON.parse(document.querySelector("#settings").textContent);
const editable = new Compartment();
const editMode = (value) => [EditorView.editable.of(value), EditorState.readOnly.of(!value)];
const theme = EditorView.theme({
  "&": { height: "100%", backgroundColor: "transparent" },
  "&.cm-focused": { outline: "none" },
  ".cm-scroller": { fontFamily: "ui-monospace, Menlo, Consolas, monospace" },
  ".cm-gutters": { backgroundColor: "transparent" },
}, { dark });

const view = new EditorView({
  doc: code,
  extensions: [
    basicSetup, javascript(), dark ? oneDark : [], theme, editable.of(editMode(enabled)),
    linter(null),
    EditorState.transactionExtender.of((tr) =>
      tr.docChanged ? { effects: setDiagnosticsEffect.of([]) } : null),
  ],
  parent: document.querySelector("#editor"),
});

window.chatboxEditor = {
  read() {
    return view.state.doc.toString();
  },
  focus() {
    view.focus();
  },
  find() {
    openSearchPanel(view);
  },
  setEnabled(value) {
    view.dispatch({ effects: editable.reconfigure(editMode(value)) });
    view.dom.classList.toggle("cm-chatbox-readonly", !value);
  },
  showSyntaxError({ line, column, message }) {
    const { doc } = view.state;
    const row = doc.line(Math.min(line, doc.lines));
    const position = Math.min(row.from + column - 1, row.to);
    const mark = Math.max(row.from, Math.min(position, row.to - 1));
    const word = view.state.wordAt(mark);
    const from = word?.from ?? mark;
    const to = word?.to ?? Math.min(mark + 1, row.to);
    view.dispatch(setDiagnostics(view.state, [{ from, to, severity: "error", message }]));
    view.dispatch({ effects: EditorView.scrollIntoView(from) });
    return true;
  },
};

view.dom.classList.toggle("cm-chatbox-readonly", !enabled);
window.addEventListener("load", () => window.ipc?.postMessage("ready"), { once: true });
