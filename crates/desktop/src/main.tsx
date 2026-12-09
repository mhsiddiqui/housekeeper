import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import App from "./App";
import { smokeMode } from "./api";
import { applyTheme, browserStore, readSettings } from "./settings";
import { runSmoke } from "./smoke";
import "./styles.css";

// Before anything renders, so the first frame already has the chosen theme.
applyTheme(readSettings(browserStore()).theme);

const root = document.getElementById("root");
if (!root) throw new Error("index.html has no #root element");
createRoot(root).render(
  <StrictMode>
    <App />
  </StrictMode>,
);

// Started by CI to check itself: read through every view's commands and report, which ends the app. Outside the
// desktop app (a browser, the tests) there is no backend to ask, which is no self-check.
void smokeMode().then(
  (on) => {
    if (on) void runSmoke();
  },
  () => undefined,
);
