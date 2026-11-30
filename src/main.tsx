import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import "@fontsource-variable/figtree"; // UI font (SIL OFL), bundled: the app works offline
import "@fontsource-variable/newsreader"; // display font for titles and big numbers (SIL OFL)
import App from "./App";
import "./styles.css";

createRoot(document.getElementById("racine")!).render(
  <StrictMode>
    <App />
  </StrictMode>,
);
