import React from "react";
import ReactDOM from "react-dom/client";
import Hud from "./Hud";
import "./styles.css";

ReactDOM.createRoot(document.getElementById("hud-root")!).render(
  <React.StrictMode>
    <Hud />
  </React.StrictMode>
);
