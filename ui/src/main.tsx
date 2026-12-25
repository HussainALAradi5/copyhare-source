import "@fontsource-variable/inter";
import "./styles/app.css";
import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import { HashRouter } from "react-router";
import { MotionConfig } from "motion/react";
import { App } from "./app/app";
import { CopyWindowPage } from "./pages/copy-window/copy-window-page";
import { startDisplay } from "./services/settings/display-settings";

/** The copy window loads the same page at `#/copy`, without the main window's frame. */
const isCopyWindow = window.location.hash === "#/copy";

const root = document.getElementById("root");
if (!root) throw new Error("index.html has no #root");

// The text size first, so nothing jumps after it shows.
await startDisplay();
createRoot(root).render(
  <StrictMode>
    <MotionConfig reducedMotion="user">
      {isCopyWindow ? (
        <CopyWindowPage />
      ) : (
        <HashRouter>
          <App />
        </HashRouter>
      )}
    </MotionConfig>
  </StrictMode>,
);
