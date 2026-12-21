import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import App from "./App";
import { Overlay } from "./components/Overlay";
import { Marks } from "./components/Marks";
import "./index.css";

const view = new URLSearchParams(window.location.search).get("view");
const overlay = view === "overlay";

createRoot(document.getElementById("root")!).render(<StrictMode>{view === "marks" ? <Marks /> : overlay ? <Overlay /> : <App />}</StrictMode>);
