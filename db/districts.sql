-- Закрепление инспекторов за округами: инспектору — один или несколько округов, за округом — несколько инспекторов.
-- district_code — первые пять знаков ОКТМО (как в кабинете администратора: «27701» — Калининград).
-- Файл исполняют и загрузчик (после schema.sql), и сервер при запуске: в базе, загруженной раньше, этой таблицы нет.
-- Заполняет сервер при запуске, если таблица пуста, или команда `inspector districts`.
create table if not exists inspector_districts (
    inspector_id int not null references inspectors (id) on delete cascade,
    district_code text not null check (district_code ~ '^[0-9]{5}$'),
    primary key (inspector_id, district_code)
);
create index if not exists inspector_districts_district on inspector_districts (district_code);
