import { StrictMode } from "react";
import { createRoot } from "react-dom/client";

import "./styles.css";
import { SurfaceWorkbench, type SurfaceWorkbenchProps } from "./SurfaceWorkbench";

export function mountWorkbench(props: SurfaceWorkbenchProps) {
  createRoot(document.getElementById("root") as HTMLElement).render(
    <StrictMode>
      <SurfaceWorkbench {...props} />
    </StrictMode>,
  );
}
