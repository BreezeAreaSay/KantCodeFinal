// Адреса страниц. Этот файл общий: экраны его не правят.
import { Navigate, Route, Routes } from "react-router-dom";
import { CompaniesPage } from "./pages/companies/CompaniesPage";
import { CompanyPage } from "./pages/companies/CompanyPage";
import { DeadlinesPage } from "./pages/deadlines/DeadlinesPage";
import { HousePage } from "./pages/house/HousePage";
import { LoadPage } from "./pages/load/LoadPage";
import { PlanPage } from "./pages/plan/PlanPage";
import { VisitsPage } from "./pages/visits/VisitsPage";
import { Shell } from "./shell/Shell";

export function App() {
  return (
    <Routes>
      <Route element={<Shell />}>
        <Route index element={<Navigate to="/plan" replace />} />
        <Route path="/plan" element={<PlanPage />} />
        <Route path="/plan/:appealId" element={<PlanPage />} />
        <Route path="/deadlines" element={<DeadlinesPage />} />
        <Route path="/visits" element={<VisitsPage />} />
        <Route path="/companies" element={<CompaniesPage />} />
        <Route path="/companies/:inn" element={<CompanyPage />} />
        <Route path="/houses/:houseId" element={<HousePage />} />
        <Route path="/load" element={<LoadPage />} />
        <Route path="*" element={<Navigate to="/plan" replace />} />
      </Route>
    </Routes>
  );
}
