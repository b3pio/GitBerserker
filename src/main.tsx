import React from "react";
import ReactDOM from "react-dom/client";
import { QueryClientProvider } from "@tanstack/react-query";
import { App } from "./App";
import { qc } from "./lib/queries";
import { useStore } from "./lib/store";
import { api } from "./lib/api";
import { applyCachedTheme } from "./lib/theme";
import "./index.css";

// Handle for the CDP smoke scripts in /scripts.
(window as unknown as { __gb: unknown }).__gb = { useStore, qc, api };

applyCachedTheme();

ReactDOM.createRoot(document.getElementById("root") as HTMLElement).render(
  <React.StrictMode>
    <QueryClientProvider client={qc}>
      <App />
    </QueryClientProvider>
  </React.StrictMode>,
);
