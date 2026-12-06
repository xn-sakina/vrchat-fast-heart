// Carbon input sources can send the original ASCII arrow character codes.
// AppKit also has private-use Unicode values for the same navigation keys.
const arrow = new Map([
  ["\x1c", "Left"], ["\x1d", "Right"], ["\x1e", "Up"], ["\x1f", "Down"],
  ["\uf702", "Left"], ["\uf703", "Right"], ["\uf700", "Up"], ["\uf701", "Down"],
]);

const lineBoundary = { Left: "Home", Right: "End", Up: "Top", Down: "Bottom" };
const wordBoundary = { Left: "WordLeft", Right: "WordRight" };

export function installMacInput(container, view, model) {
  const codeHasFocus = () => view.hasTextFocus() ||
    container.ownerDocument.activeElement?.matches("textarea.inputarea");

  function move(direction, event) {
    const movement = event.metaKey ? lineBoundary[direction] :
      event.altKey ? wordBoundary[direction] ?? direction : direction;
    view.trigger("keyboard", `cursor${movement}${event.shiftKey ? "Select" : ""}`);
  }

  container.addEventListener("keydown", (event) => {
    // Keep normal Monaco keybindings and native IME navigation in charge.
    if (!arrow.has(event.key) || event.isComposing || !codeHasFocus()) return;
    const physical = /^Arrow(Left|Right|Up|Down)$/.exec(event.code);
    if (event.ctrlKey && !physical) return;
    event.preventDefault();
    event.stopImmediatePropagation();
    move(physical?.[1] ?? arrow.get(event.key), event);
  }, true);

  let pendingInput;
  container.addEventListener("beforeinput", (event) => {
    pendingInput = undefined;
    if (!arrow.has(event.data) || !codeHasFocus() ||
        !["insertText", "insertCompositionText"].includes(event.inputType)) return;
    if (event.cancelable) {
      event.preventDefault();
      if (!event.isComposing) move(arrow.get(event.data), event);
    } else {
      // IMEs can commit text without a usable keydown, or with a noncancelable
      // beforeinput. Restore Monaco's textarea before its input handler runs.
      const { target } = event;
      pendingInput = {
        target, data: event.data, value: target.value,
        start: target.selectionStart, end: target.selectionEnd,
        direction: target.selectionDirection,
      };
    }
  }, true);

  container.addEventListener("input", (event) => {
    const previous = pendingInput;
    pendingInput = undefined;
    if (!previous || previous.target !== event.target || previous.data !== event.data) return;
    event.stopImmediatePropagation();
    previous.target.value = previous.value;
    previous.target.setSelectionRange(previous.start, previous.end, previous.direction);
    if (!event.isComposing) move(arrow.get(event.data), event);
  }, true);

  let commitCut;
  let cutId = 0;
  return {
    clipboard(command) {
      if (command === "paste") {
        window.ipc.postMessage(JSON.stringify({ type: "paste" }));
        return;
      }

      let text;
      let finishCut;
      if (codeHasFocus()) {
        const selections = view.getSelections();
        if (selections.length === 1 && selections[0].isEmpty()) {
          text = model.getLineContent(selections[0].positionLineNumber) + model.getEOL();
        } else {
          const ordered = [...selections].sort((a, b) =>
            a.startLineNumber - b.startLineNumber || a.startColumn - b.startColumn);
          text = ordered.map((range) => model.getValueInRange(range)).join(model.getEOL());
        }
        const version = model.getVersionId();
        if (command === "cut" && !view.getRawOptions().readOnly) {
          finishCut = () => {
            const current = view.getSelections();
            if (model.getVersionId() === version && current.length === selections.length &&
                current.every((selection, i) => selection.equalsSelection(selections[i]))) {
              view.trigger("keyboard", "cut");
            }
          };
        }
      } else {
        const field = focusedField(container);
        if (!field) return;
        const { value, selectionStart: start, selectionEnd: end } = field;
        text = value.slice(start, end);
        if (command === "cut" && !field.readOnly) {
          finishCut = () => {
            if (field.value === value && field.selectionStart === start && field.selectionEnd === end) {
              replaceFieldSelection(field, "");
            }
          };
        }
      }
      if (!text) return;
      if (finishCut) {
        cutId = (cutId + 1) >>> 0;
        commitCut = finishCut;
        window.ipc.postMessage(JSON.stringify({ type: "cut", text, id: cutId }));
      } else {
        window.ipc.postMessage(JSON.stringify({ type: "copy", text }));
      }
    },
    completeCut(id, written) {
      if (id !== cutId) return;
      const cut = commitCut;
      commitCut = undefined;
      if (written) cut?.();
    },
    pasteFromSystem(text) {
      if (codeHasFocus()) {
        view.trigger("keyboard", "paste", { text });
      } else {
        const field = focusedField(container);
        if (field && !field.readOnly) replaceFieldSelection(field, text);
      }
    },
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
