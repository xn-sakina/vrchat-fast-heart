# GPUI Component source

This snapshot contains the UI and macro crates from [GPUI Component v0.2.0](https://github.com/longbridge/gpui-component/tree/ca9d5b77e2f768b0f911999ee43c0b5e9104edc1), under the accompanying Apache 2.0 license.

The local input changes calculate caret bounds and scrollbar range from the same text viewport, and keep vertical keyboard navigation within the available visual rows. The highlighter supplies exact capture text to Tree-sitter predicates and calculates edit positions from the corresponding versions of the text. The workspace manifest omits upstream examples that are outside this snapshot.

Disabled text inputs keep their layout and show their value in the muted foreground color. They skip focus registration and text input handling and use the unavailable cursor.
