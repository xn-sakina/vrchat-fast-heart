const commands = { c: "copy", x: "cut", v: "paste" };
const physicalCommands = { KeyC: "copy", KeyX: "cut", KeyV: "paste" };

export function installClipboard(container, view, model, macOS) {
  let nextId = 0;
  const pendingEdits = new Map();

  function request(type, complete, text) {
    const id = ++nextId;
    pendingEdits.set(id, complete);
    window.ipc.postMessage(JSON.stringify({ type, id, text }));
  }

  function clipboard(command) {
    const inCode = view.hasTextFocus();
    const field = inCode ? null : focusedField(container);
    if (!inCode && !field) return false;

    const readOnly = inCode ? view.getRawOptions().readOnly : field.readOnly;
    if (command === "paste") {
      if (!readOnly) {
        request("paste", (text) => {
          if (!text) return;
          if (inCode && view.hasTextFocus() && !view.getRawOptions().readOnly) {
            view.trigger("keyboard", "paste", { text });
          } else if (field && focusedField(container) === field && !field.readOnly) {
            replaceFieldSelection(field, text);
          }
        });
      }
      return true;
    }

    let text;
    let cut;
    if (inCode) {
      const selections = view.getSelections();
      const eol = model.getEOL();
      if (selections.every((selection) => selection.isEmpty())) {
        const lines = [...new Set(selections.map((selection) => selection.positionLineNumber))];
        text = lines.sort((a, b) => a - b).map((line) => model.getLineContent(line) + eol).join("");
      } else {
        const ordered = [...selections].sort((a, b) =>
          a.startLineNumber - b.startLineNumber || a.startColumn - b.startColumn);
        text = ordered.map((range) => model.getValueInRange(range)).join(eol);
      }
      const version = model.getVersionId();
      cut = () => {
        if (!view.hasTextFocus() || view.getRawOptions().readOnly || model.getVersionId() !== version) return;
        const current = view.getSelections();
        if (current.length === selections.length &&
            current.every((selection, i) => selection.equalsSelection(selections[i]))) {
          view.trigger("keyboard", "cut");
        }
      };
    } else {
      const { value, selectionStart: start, selectionEnd: end } = field;
      text = value.slice(start, end);
      cut = () => {
        if (focusedField(container) === field && !field.readOnly && field.value === value &&
            field.selectionStart === start && field.selectionEnd === end) {
          replaceFieldSelection(field, "");
        }
      };
    }

    if (text && command === "cut" && !readOnly) {
      request("cut", (written) => { if (written) cut(); }, text);
    } else if (text) {
      window.ipc.postMessage(JSON.stringify({ type: "copy", text }));
    }
    return true;
  }

  container.addEventListener("keydown", (event) => {
    const shortcut = macOS ? event.metaKey && !event.ctrlKey : event.ctrlKey && !event.metaKey;
    if (!shortcut || event.altKey || event.isComposing) return;
    const key = event.key.toLowerCase();
    const command = /^[a-z]$/.test(key) ? commands[key] : physicalCommands[event.code];
    if (!command || (event.shiftKey && command !== "paste") || !clipboard(command)) return;
    event.preventDefault();
    event.stopImmediatePropagation();
  }, true);

  for (const command of ["copy", "cut", "paste"]) {
    container.addEventListener(command, (event) => {
      if (!clipboard(command)) return;
      event.preventDefault();
      event.stopImmediatePropagation();
    }, true);
  }

  return function completeClipboard(id, result) {
    const complete = pendingEdits.get(id);
    pendingEdits.delete(id);
    complete?.(result);
  };
}

function focusedField(container) {
  const field = container.ownerDocument.activeElement;
  return container.contains(field) && field.selectionStart != null ? field : null;
}

function replaceFieldSelection(field, text) {
  field.setRangeText(text, field.selectionStart, field.selectionEnd, "end");
  field.dispatchEvent(new Event("input", { bubbles: true }));
}
