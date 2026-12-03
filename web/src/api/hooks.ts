// Готовые запросы к серверу. Экраны берут данные только отсюда.
import { keepPreviousData, useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { apiGet, apiPost } from "./client";
import type {
  AppealDetail, CompanyBrief, CompanyDetail, DeadlinesResponse, Draft, DraftBody, HouseDetail, HouseSearchItem,
  LoadResponse, Meta, NewAppealBody, NewEventBody, QueueFilters, QueueResponse, VisitsResponse,
} from "./types";

export const useMeta = () => useQuery({ queryKey: ["meta"], queryFn: () => apiGet<Meta>("/api/meta") });

export const useQueue = (filters: QueueFilters = {}) =>
  useQuery({
    queryKey: ["queue", filters],
    queryFn: () => apiGet<QueueResponse>("/api/queue", { ...filters }),
    placeholderData: keepPreviousData,
  });

export const useAppeal = (id: number | null | undefined) =>
  useQuery({ queryKey: ["appeal", id], queryFn: () => apiGet<AppealDetail>(`/api/appeals/${id}`), enabled: id != null });

export const useHouse = (id: number | null | undefined) =>
  useQuery({ queryKey: ["house", id], queryFn: () => apiGet<HouseDetail>(`/api/houses/${id}`), enabled: id != null });

export const useHouseSearch = (search: string) =>
  useQuery({
    queryKey: ["house-search", search],
    queryFn: () => apiGet<HouseSearchItem[]>("/api/houses", { search }),
    enabled: search.trim().length >= 3,
    placeholderData: keepPreviousData,
  });

export const useCompanySearch = (search: string) =>
  useQuery({
    queryKey: ["company-search", search],
    queryFn: () => apiGet<CompanyBrief[]>("/api/companies", { search, limit: 30 }),
    placeholderData: keepPreviousData,
  });

export const useCompany = (inn: string | null | undefined) =>
  useQuery({ queryKey: ["company", inn], queryFn: () => apiGet<CompanyDetail>(`/api/companies/${inn}`), enabled: !!inn });

export const useDeadlines = (days = 14, assignee?: number) =>
  useQuery({
    queryKey: ["deadlines", days, assignee],
    queryFn: () => apiGet<DeadlinesResponse>("/api/deadlines", { days, assignee }),
    placeholderData: keepPreviousData,
  });

export const useVisits = (params: { day?: string; inspector?: number; start_lat?: number; start_lon?: number } = {}) =>
  useQuery({ queryKey: ["visits", params], queryFn: () => apiGet<VisitsResponse>("/api/visits", { ...params }) });

export const useLoad = () => useQuery({ queryKey: ["load"], queryFn: () => apiGet<LoadResponse>("/api/load") });

/** После любого действия очередь, сроки и счётчики устаревают — обновляем их разом. */
function useRefreshAll() {
  const qc = useQueryClient();
  return (appeal?: AppealDetail) => {
    if (appeal) qc.setQueryData(["appeal", appeal.id], appeal);
    for (const key of ["queue", "meta", "deadlines", "load", "visits", "house", "company"]) {
      qc.invalidateQueries({ queryKey: [key] });
    }
  };
}

/** Действие инспектора по обращению. Возвращает обновлённую карточку. */
export function useAddEvent(appealId: number) {
  const refresh = useRefreshAll();
  return useMutation({
    mutationFn: (body: NewEventBody) => apiPost<AppealDetail>(`/api/appeals/${appealId}/events`, body),
    onSuccess: (appeal) => refresh(appeal),
  });
}

/** Черновик письма. Ничего не сохраняет: отправку фиксирует действие uk_request_sent или citizen_answered. */
export function useDraft(appealId: number) {
  return useMutation({ mutationFn: (body: DraftBody) => apiPost<Draft>(`/api/appeals/${appealId}/draft`, body) });
}

export function useCreateAppeal() {
  const refresh = useRefreshAll();
  return useMutation({
    mutationFn: (body: NewAppealBody) => apiPost<AppealDetail>("/api/appeals", body),
    onSuccess: (appeal) => refresh(appeal),
  });
}
