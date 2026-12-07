// Some input services emit the old arrow-key character codes as text.
const directions = new Map([
  ["\x1c", "ArrowLeft"], ["\x1d", "ArrowRight"], ["\x1e", "ArrowUp"], ["\x1f", "ArrowDown"],
  ["\uf702", "ArrowLeft"], ["\uf703", "ArrowRight"], ["\uf700", "ArrowUp"], ["\uf701", "ArrowDown"],
]);
const standardArrows = new Set(directions.values());
const wordEdges = { ArrowLeft: "WordLeft", ArrowRight: "WordRight" };
const lineEdges = { ArrowLeft: "Home", ArrowRight: "End", ArrowUp: "Top", ArrowDown: "Bottom" };
const pairWindow = 48;

export function installNavigationInput(container, view, signal) {
  const pressed = new Map();
  const pending = [];
  let lastKey;
  let lastRecovery;
  let uncancelable;
  const capture = { capture: true, signal };

  function legacyMove(direction, { metaKey, altKey, shiftKey }) {
    const movement = metaKey ? lineEdges[direction] :
      altKey ? wordEdges[direction] ?? direction.slice(5) : direction.slice(5);
    view.trigger("keyboard", "cursor" + movement + (shiftKey ? "Select" : ""));
  }

  function paired(gesture, direction, event) {
    return gesture?.direction === direction &&
      Math.abs(event.timeStamp - gesture.timeStamp) <= pairWindow;
  }

  function consume(gesture) {
    clearTimeout(gesture.timer);
    pending.splice(pending.indexOf(gesture), 1);
  }

  container.addEventListener("keydown", (event) => {
    if (!view.hasTextFocus() || event.isComposing) return;
    const standard = standardArrows.has(event.key);
    const physical = standardArrows.has(event.code);
    const direction = standard ? event.key : physical ? event.code : directions.get(event.key);
    if (!direction || (event.ctrlKey && !standard && !physical)) {
      lastKey = { direction: null, timeStamp: event.timeStamp, control: event.ctrlKey };
      return;
    }

    const recovered = paired(lastRecovery, direction, event);
    if (recovered) lastRecovery = undefined;
    const duplicate = !event.repeat && (paired(pressed.get(direction), direction, event) || recovered);
    lastKey = { direction, timeStamp: event.timeStamp };
    pressed.set(direction, lastKey);
    const matchingText = pending.find((gesture) => paired(gesture, direction, event));
    if (matchingText) consume(matchingText);
    if (standard && !duplicate) return;

    event.preventDefault();
    event.stopImmediatePropagation();
    if (!duplicate) legacyMove(direction, event);
  }, capture);

  container.addEventListener("keyup", (event) => {
    pressed.delete(standardArrows.has(event.code) ? event.code :
      standardArrows.has(event.key) ? event.key : directions.get(event.key));
  }, capture);

  function handleLegacyText(direction, event) {
    if (event.isComposing) return;
    // Allow a keyboard event to own the gesture regardless of delivery order.
    if (paired(lastKey, direction, event) || (lastKey?.control && paired(lastKey, null, event))) {
      lastKey = undefined;
      return;
    }
    const gesture = {
      direction,
      timeStamp: event.timeStamp,
      timer: setTimeout(() => {
        consume(gesture);
        if (!view.hasTextFocus()) return;
        lastRecovery = gesture;
        legacyMove(direction, event);
      }, pairWindow),
    };
    pending.push(gesture);
  }

  container.addEventListener("beforeinput", (event) => {
    uncancelable = undefined;
    const direction = directions.get(event.data);
    if (!direction || !view.hasTextFocus() ||
        !["insertText", "insertCompositionText"].includes(event.inputType)) return;

    if (event.cancelable) {
      event.preventDefault();
      handleLegacyText(direction, event);
    } else {
      const target = event.target;
      if (typeof target.value !== "string" || target.selectionStart === null) return;
      uncancelable = {
        target, data: event.data, direction, value: target.value,
        start: target.selectionStart, end: target.selectionEnd, selection: target.selectionDirection,
      };
    }
  }, capture);

  container.addEventListener("input", (event) => {
    const previous = uncancelable;
    uncancelable = undefined;
    if (!previous || previous.target !== event.target || previous.data !== event.data) return;
    event.stopImmediatePropagation();
    previous.target.value = previous.value;
    previous.target.setSelectionRange(previous.start, previous.end, previous.selection);
    handleLegacyText(previous.direction, event);
  }, capture);

  function reset() {
    pressed.clear();
    for (const gesture of pending) clearTimeout(gesture.timer);
    pending.length = 0;
    lastKey = lastRecovery = uncancelable = undefined;
  }

  container.addEventListener("focusout", reset, capture);
  signal?.addEventListener("abort", reset, { once: true });
}
