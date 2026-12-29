import { Navigate, Route, Routes } from "react-router-dom";

import { AiPage } from "./pages/AiPage";
import { RecordingsPage } from "./pages/RecordingsPage";
import { ReviewPage } from "./pages/ReviewPage";
import { SettingsPage } from "./pages/SettingsPage";
import { HomePage, SetupPage } from "./pages/SetupPage";
import { TuningPage } from "./pages/TuningPage";
import { Shell } from "./Shell";

export default function App() {
  return (
    <Shell>
      <Routes>
        <Route path="/" element={<HomePage />} />
        <Route path="/setup" element={<SetupPage />} />
        <Route path="/recordings" element={<RecordingsPage />} />
        <Route path="/sessions/:sessionId" element={<ReviewPage />} />
        <Route path="/tuning" element={<TuningPage />} />
        <Route path="/ai" element={<AiPage />} />
        <Route path="/settings" element={<SettingsPage />} />
        <Route path="*" element={<Navigate to="/" replace />} />
      </Routes>
    </Shell>
  );
}
