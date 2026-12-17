## Project philosophy

- Windows-first.
- Native Rust + GPUI.
- Keyboard-first.
- Vim by default.
- TypeScript ecosystem only.
- No AI.
- No extensions.
- No telemetry.
- No embedded browser.
- No unnecessary background processes.
- Minimal configuration.
- Performance is a feature.

## Code style

- Use block comments (`/* ... */`) for all comments, including single-line comments. Never use `//`, `///`, or `//!`.
- Separate distinct logical steps with one blank line. Keep closely related statements together, such as a declaration and the check or assertion that immediately uses it.

```ts
const state = getState()
if (!state) return

const match = findMatch(state)
expect(match).toBeDefined()
```
