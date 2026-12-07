// Carbon input sources can send the original ASCII arrow character codes.
// AppKit also has private-use Unicode values for the same navigation keys.
const arrow = new Map([
  ["\x1c", "Left"], ["\x1d", "Right"], ["\x1e", "Up"], ["\x1f", "Down"],
  ["\uf702", "Left"], ["\uf703", "Right"], ["\uf700", "Up"], ["\uf701", "Down"],
]);

const lineBoundary = { Left: "Home", Right: "End", Up: "Top", Down: "Bottom" };
const wordBoundary = { Left: "WordLeft", Right: "WordRight" };

export function installMacInput(container, view, codeHasFocus) {
  function move(direction, event) {
    const movement = event.metaKey ? lineBoundary[direction] :
      event.altKey ? wordBoundary[direction] ?? direction : direction;
    view.trigger("keyboard", `cursor${movement}${event.shiftKey ? "Select" : ""}`);
  }

  let arrowKeyDown = false;
  container.addEventListener("keydown", (event) => {
    arrowKeyDown = false;
    if (event.isComposing || !codeHasFocus()) return;
    if (/^Arrow(Left|Right|Up|Down)$/.test(event.key)) {
      // Monaco already handles normal arrow keydown events.
      arrowKeyDown = true;
      return;
    }
    const physical = /^Arrow(Left|Right|Up|Down)$/.exec(event.code)?.[1];
    const direction = physical ?? arrow.get(event.key);
    if (!direction || (event.ctrlKey && !physical)) return;

    arrowKeyDown = true;
    event.preventDefault();
    event.stopImmediatePropagation();
    move(direction, event);
  }, true);

  container.addEventListener("keyup", () => { arrowKeyDown = false; }, true);
  container.addEventListener("focusout", () => { arrowKeyDown = false; }, true);

  let pendingInput;
  container.addEventListener("beforeinput", (event) => {
    pendingInput = undefined;
    if (!arrow.has(event.data) || !codeHasFocus() ||
        !["insertText", "insertCompositionText"].includes(event.inputType)) return;
    // WebKit can emit the legacy input event after the same keydown. Only
    // move here when the input method did not provide a usable keydown.
    const direction = arrowKeyDown || event.isComposing ? undefined : arrow.get(event.data);
    if (event.cancelable) {
      event.preventDefault();
      if (direction) move(direction, event);
    } else {
      // IMEs can commit text without a usable keydown, or with a noncancelable
      // beforeinput. Restore Monaco's textarea before its input handler runs.
      const { target } = event;
      pendingInput = {
        target, direction, data: event.data, value: target.value,
        start: target.selectionStart, end: target.selectionEnd,
        selectionDirection: target.selectionDirection,
      };
    }
  }, true);

  container.addEventListener("input", (event) => {
    const previous = pendingInput;
    pendingInput = undefined;
    if (!previous || previous.target !== event.target || previous.data !== event.data) return;
    event.stopImmediatePropagation();
    previous.target.value = previous.value;
    previous.target.setSelectionRange(previous.start, previous.end, previous.selectionDirection);
    if (previous.direction && !event.isComposing) move(previous.direction, event);
  }, true);
}
