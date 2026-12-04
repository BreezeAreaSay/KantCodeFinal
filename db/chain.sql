-- Цепочка «контрольное мероприятие → предписание → проверка исполнения».
-- Файл исполняет сервер при запуске: в базе, загруженной раньше, этих столбцов нет. Повторный запуск ничего не меняет.
alter table prescriptions add column if not exists appeal_id bigint references appeals (id) on delete set null;
create index if not exists prescriptions_appeal on prescriptions (appeal_id);
alter table appeal_state add column if not exists chain_status text not null default 'нет';
alter table appeal_state add column if not exists presc_number text;
alter table appeal_state add column if not exists presc_deadline date;
alter table appeal_state add column if not exists presc_check date;
