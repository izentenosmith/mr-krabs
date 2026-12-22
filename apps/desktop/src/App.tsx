import { useState } from "react";
import { RouterProvider, type RouterHistory } from "@tanstack/react-router";

import { loadLensPreference } from "@/features/lens/lens";
import { createAppRouter } from "@/router";

export default function App({ history }: { history?: RouterHistory }) {
  const [router] = useState(() => {
    loadLensPreference(); // the window starts on this Mac's last lens (MASTER §5.1)
    return createAppRouter(history);
  });
  return <RouterProvider router={router} />;
}
