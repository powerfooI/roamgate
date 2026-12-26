import { noteAndroidApp } from "./androidApp";
import { bridge } from "./api";
import { copyFromHomeOnce } from "./homeCopy";
import { startHomePreferences } from "./homePreferences";
import { initializeLayoutPreferences } from "./layoutPreferences";
import { initializeShortcutPreferences } from "./shortcutPreferences";
import { initializeInstanceName } from "./instanceName";
import React from "react";
import ReactDOM from "react-dom/client";
import "./styles/tokens.css";
import "./styles/base.css";
import "./styles/vendor.css";
import NativeApp from "./NativeApp";
import { terminalWorkspace } from "./workspaceRoute";
import { lazyWithReload } from "./lazyWithReload";
import { OverlayScrollbarLayer } from "./components/OverlayScrollbarLayer";

class ErrorBoundary extends React.Component<
  { children: React.ReactNode },
  { error: Error | null }
> {
  state = { error: null as Error | null };
  static getDerivedStateFromError(error: Error) {
    return { error };
  }
  render() {
    if (this.state.error) {
      return (
        <pre
          style={{
            color: "#ff9a9a",
            padding: 20,
            whiteSpace: "pre-wrap",
            fontFamily: "monospace",
          }}
        >
          {this.state.error.message}
          {"\n\n"}
          {this.state.error.stack}
        </pre>
      );
    }
    return this.props.children;
  }
}

// Opened by the Roamgate Android app: its calls can go to the app.
noteAndroidApp();
initializeLayoutPreferences();
// A node's page takes the home page's appearance and behaviour.
const preferencesHome = bridge.homeForPreferences();
if (preferencesHome) {
  startHomePreferences(preferencesHome);
  // Its first visit starts from what the home's page kept in this browser.
  copyFromHomeOnce(preferencesHome);
}
initializeShortcutPreferences();
const stopInstanceNameSync = initializeInstanceName();
if (import.meta.hot) import.meta.hot.dispose(stopInstanceNameSync);

// A terminal workspace has its own lifetime. Its store, sockets, effects and
// keyboard shortcuts are never mounted over a native project.
const compatibility = terminalWorkspace(location, bridge.nodeHomeOrigin);
const TerminalApp = lazyWithReload("terminal-workspace", () => import("./App"));
if (!compatibility) {
  window.addEventListener("hashchange", () => {
    if (terminalWorkspace(location, bridge.nodeHomeOrigin)) location.reload();
  });
  bridge.connect();
}

ReactDOM.createRoot(document.getElementById("root")!).render(
  <React.StrictMode>
    <ErrorBoundary>
      {compatibility ? (
        <React.Suspense fallback={null}>
          <TerminalApp />
        </React.Suspense>
      ) : (
        <NativeApp />
      )}
      <OverlayScrollbarLayer />
    </ErrorBoundary>
  </React.StrictMode>,
);
