import React from "react";
import ReactDOM from "react-dom/client";
import { App } from "./App";
import { FloatingPrompter } from "./FloatingPrompter";
import "./styles.css";
import "./recorder.css";
import "./theme.css";

const isPrompterWindow = new URLSearchParams(window.location.search).get("window") === "prompter";

ReactDOM.createRoot(document.getElementById("root")!).render(
  <React.StrictMode>
    {isPrompterWindow ? <FloatingPrompter /> : <App />}
  </React.StrictMode>
);
