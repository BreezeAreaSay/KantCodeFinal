// Заглушка. Экран делает агент 1: очередь, фильтры, окно нового обращения.
import { Empty } from "../../../ui";

export function QueuePanel(_: { selectedId: number | null; onSelect: (id: number) => void }) {
  return <Empty>Очередь обращений</Empty>;
}
