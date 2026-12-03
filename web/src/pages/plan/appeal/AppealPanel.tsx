// Заглушка. Экран делает агент 2: карточка обращения, панель дома, действия, окно писем.
import { Empty } from "../../../ui";

export function AppealPanel({ appealId }: { appealId: number | null }) {
  return <Empty>{appealId ? `Обращение ${appealId}` : "Выберите обращение в очереди слева"}</Empty>;
}
