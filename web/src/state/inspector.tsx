// Кто сейчас работает. Входа по паролю в прототипе нет: инспектор выбирается в шапке и запоминается в браузере.
import { createContext, useContext, useState, type ReactNode } from "react";

const KEY = "inspector-id";
const Ctx = createContext<{ inspectorId: number; setInspectorId: (id: number) => void }>({ inspectorId: 1, setInspectorId: () => {} });

export function InspectorProvider({ children }: { children: ReactNode }) {
  const [inspectorId, setId] = useState<number>(() => {
    try {
      return Number(localStorage.getItem(KEY)) || 1;
    } catch {
      return 1;
    }
  });
  const setInspectorId = (id: number) => {
    setId(id);
    try {
      localStorage.setItem(KEY, String(id));
    } catch {
      /* хранилище недоступно — выбор живёт до перезагрузки */
    }
  };
  return <Ctx.Provider value={{ inspectorId, setInspectorId }}>{children}</Ctx.Provider>;
}

export const useInspector = () => useContext(Ctx);
