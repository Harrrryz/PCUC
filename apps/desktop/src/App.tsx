import { Navigate, NavLink, Route, Routes } from "react-router-dom";

import { LivePage } from "./pages/LivePage";
import { RecordingsPage } from "./pages/RecordingsPage";
import { ReviewPage } from "./pages/ReviewPage";
import { SettingsPage } from "./pages/SettingsPage";

export default function App() {
  return (
    <>
      <header className="topbar">
        <NavLink to="/" className="brand">
          PCUC
        </NavLink>
        <nav>
          <NavLink to="/" end>
            实时
          </NavLink>
          <NavLink to="/recordings">录制</NavLink>
          <NavLink to="/settings">设置</NavLink>
        </nav>
      </header>
      <main>
        <Routes>
          <Route path="/" element={<LivePage />} />
          <Route path="/recordings" element={<RecordingsPage />} />
          <Route path="/sessions/:sessionId" element={<ReviewPage />} />
          <Route path="/settings" element={<SettingsPage />} />
          <Route path="*" element={<Navigate to="/" replace />} />
        </Routes>
      </main>
    </>
  );
}
