// План на день: слева очередь, справа открытое обращение. Адрес страницы — /plan/:appealId.
import { useNavigate, useParams } from "react-router-dom";
import { AppealPanel } from "./appeal/AppealPanel";
import { QueuePanel } from "./queue/QueuePanel";

export function PlanPage() {
  const { appealId } = useParams();
  const navigate = useNavigate();
  const selectedId = appealId ? Number(appealId) : null;
  return (
    <div className="plan">
      <div className="plan__queue"><QueuePanel selectedId={selectedId} onSelect={(id, opts) => navigate(`/plan/${id}`, { replace: opts?.replace })} /></div>
      <div className="plan__appeal"><AppealPanel appealId={selectedId} /></div>
    </div>
  );
}
