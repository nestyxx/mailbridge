import React from "react";
import ReactDOM from "react-dom/client";
import App from "./App";
import "./styles.css";
import "./listes-deroulantes";
import { appliquer, lirePreference } from "./theme";

appliquer(lirePreference()); // avant le premier affichage : pas de flash du mauvais thème

ReactDOM.createRoot(document.getElementById("root") as HTMLElement).render(
  <React.StrictMode>
    <App />
  </React.StrictMode>,
);
