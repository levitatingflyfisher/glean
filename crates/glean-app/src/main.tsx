import React from "react";
import ReactDOM from "react-dom/client";
import "./index.css";
import App from "./App";
import { applyTheme, readStoredTheme } from "./hooks/useTheme";
import { applyTextSize, readStoredTextSize } from "./hooks/useTextSize";

applyTheme(readStoredTheme());
applyTextSize(readStoredTextSize());

ReactDOM.createRoot(document.getElementById("root") as HTMLElement).render(
  <React.StrictMode>
    <App />
  </React.StrictMode>,
);
