import { Navigate, Route, Routes } from "react-router-dom";

import { LivePage } from "./pages/LivePage";
import { RecordingsPage } from "./pages/RecordingsPage";
import { ReviewPage } from "./pages/ReviewPage";
import { SettingsPage } from "./pages/SettingsPage";
import { Shell } from "./Shell";

export default function App() {
  return (
    <Shell>
      <Routes>
        <Route path="/" element={<LivePage />} />
        <Route path="/recordings" element={<RecordingsPage />} />
        <Route path="/sessions/:sessionId" element={<ReviewPage />} />
        <Route path="/settings" element={<SettingsPage />} />
        <Route path="*" element={<Navigate to="/" replace />} />
      </Routes>
    </Shell>
  );
}
