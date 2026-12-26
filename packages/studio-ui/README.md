# sarvam-studio (npm package)

The React UI of [Sarvam Studio](https://github.com/soorajshaji/sarvam-studio): a canvas for building teams of
AI agents on Sarvam AI's models. **Unofficial; not affiliated with Sarvam AI.**

Install it from a GitHub release (it is not on the npm registry):

```json
"sarvam-studio": "https://github.com/soorajshaji/sarvam-studio/releases/download/v0.1.0/sarvam-studio-0.1.0.tgz"
```

It needs React 19 and Tailwind CSS v4 in your app:

```css
@import "tailwindcss";
@import "sarvam-studio/tokens.css";   /* colours, fonts and shadows, light and dark */
@import "sarvam-studio/styles.css";   /* canvas styles */
@source "../node_modules/sarvam-studio/dist";
```

```tsx
import { Studio, tauriApi } from "sarvam-studio";

<Studio api={tauriApi(invoke, listen)} />
```

`api` is a `StudioApi`; `tauriApi` implements it over the `studio_*` commands of the `sarvam-studio-tauri`
crate. Pass `settings` to show Studio's own Settings panel (theme and API key) and apply the saved theme;
leave it off when your app has its own settings. Theme switching uses `data-theme="light" | "dark"` on `<html>`.

See the [repository README](https://github.com/soorajshaji/sarvam-studio#use-studio-in-another-app) for the
Rust and server parts.
