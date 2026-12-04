-- Этап обращения: у администратора или у инспектора.
-- Файл исполняет сервер при запуске: в базе, загруженной раньше, столбца `appeals.stage` нет.
-- Уже лежащие в базе обращения остаются у инспекторов (как работали до «Входящих»), новые — у администратора.
do $$
begin
    if not exists (select 1 from information_schema.columns where table_name = 'appeals' and column_name = 'stage') then
        alter table appeals add column stage text not null default 'inspector' check (stage in ('admin', 'inspector'));
        alter table appeals alter column stage set default 'admin';
    end if;
end $$;
create index if not exists appeals_stage on appeals (stage) where is_open;
