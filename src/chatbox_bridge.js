(function (maxMessages, maxParams, maxTextUnits) {
  // Capture guest intrinsics before user code can modify them.
  const { parse, stringify } = JSON;
  const { setPrototypeOf } = Object;
  const { isArray } = Array;
  const join = Function.prototype.call.bind(Array.prototype.join);
  const { isFinite, isInteger } = Number;
  const InputError = TypeError;
  return () => bindEntry(
    typeof main === "undefined" ? undefined : main,
    typeof render === "undefined" ? undefined : render,
  );

  function bindEntry(main, render) {
    if (main === undefined && typeof render === "function") {
      // Preserve saved scripts from before the batch API.
      return input => {
        const text = render(parse(input));
        if (typeof text !== "string") throw new InputError("JavaScript render must return a string");
        return "L" + text;
      };
    }
    if (typeof main !== "function") throw new InputError("JavaScript must define main(ctx)");

    return input => {
      const { bpm, bpm_history } = parse(input);
      let queue = setPrototypeOf([], null);
      let textUnits = 0;
      function send_osc(message) {
        if (queue === null) throw new InputError("send_osc must be called during main(ctx)");
        if (message === null || typeof message !== "object") {
          throw new InputError("send_osc expects an object with path and params");
        }
        const { path, params } = message;
        if (typeof path !== "string" || !isArray(params)) {
          throw new InputError("send_osc expects a string path and a params array");
        }
        const count = params.length;
        if (!isInteger(count) || count < 0 || count > maxParams) {
          throw new InputError(`send_osc accepts up to ${maxParams} parameters per message`);
        }
        const args = setPrototypeOf([], null);
        let units = path.length;
        for (let index = 0; index < count; index++) {
          const value = params[index];
          if (typeof value === "string") {
            units += value.length;
          } else if (typeof value !== "boolean" && !isFinite(value)) {
            throw new InputError(`OSC parameter ${index + 1} must be a string, boolean, or finite number`);
          }
          args[index] = value;
        }
        if (queue.length >= maxMessages || textUnits + units > maxTextUnits) {
          throw new InputError("OSC output exceeds the per-run message or text limit");
        }
        textUnits += units;
        queue[queue.length] = { __proto__: null, path, args };
      }
      try {
        if (main({ bpm, bpm_history, send_osc }) !== undefined) {
          throw new InputError("JavaScript main must finish synchronously without returning a value");
        }
        // Serialize only primitive strings. QuickJS's object JSON serializer can
        // consult user-modified prototypes even when the input has no prototype.
        for (let index = 0; index < queue.length; index++) {
          const { path, args } = queue[index];
          for (let param = 0; param < args.length; param++) {
            if (typeof args[param] === "string") args[param] = stringify(args[param]);
          }
          queue[index] = `{"path":${stringify(path)},"params":[${join(args, ",")}]}`;
        }
        return `[${join(queue, ",")}]`;
      } finally {
        queue = null;
      }
    };
  }
})
