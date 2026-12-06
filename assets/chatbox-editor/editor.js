import { javascript } from "@codemirror/lang-javascript";
import { Compartment, EditorState } from "@codemirror/state";
import { oneDark } from "@codemirror/theme-one-dark";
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
  extensions: [basicSetup, javascript(), dark ? oneDark : [], theme, editable.of(editMode(enabled))],
  parent: document.querySelector("#editor"),
});

window.chatboxEditor = {
  read() {
    return view.state.doc.toString();
  },
  focus() {
    view.focus();
  },
  setEnabled(value) {
    view.dispatch({ effects: editable.reconfigure(editMode(value)) });
    view.dom.toggleAttribute("inert", !value);
  },
};

view.dom.toggleAttribute("inert", !enabled);
