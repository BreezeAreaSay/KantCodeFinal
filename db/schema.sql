-- Схема базы помощника инспектора. PostgreSQL 14+.

create table if not exists meta (key text primary key, value text not null);

create table if not exists companies (
    inn text primary key,
    ogrn text, type text, name text not null, name_full text, territory text,
    legal_address text, phone text, email text, site text, dispatcher_phone text,
    houses_count int, rating_score int, rating_rank int,
    source text                                   -- откуда запись: каталог или рейтинг
);

create table if not exists houses (
    id bigserial primary key,
    municipality text not null default '', territory text, address text not null,
    houseguid text, registry_address text,
    aliases text[],                                -- как этот же дом пишут в обращениях: «ул. Невского, д. 143» при доме «137-143»
    uk_inn text references companies (inn), uk_match text,   -- uk_match: насколько надёжно найдена УК
    year_built int, lat double precision, lon double precision,
    unique (municipality, address)
);

-- Кто и когда управлял домом: из реестра лицензий ГИС ЖКХ.
create table if not exists house_management (
    id bigserial primary key,
    house_id bigint not null references houses (id) on delete cascade,
    uk_inn text references companies (inn), uk_name text,
    start_date date, end_date date, excluded_date date, exclusion_basis text
);
create index if not exists house_management_house on house_management (house_id, start_date);

create table if not exists inspectors (id int primary key, name text not null, territory text);

create table if not exists appeals (
    id bigserial primary key,
    source text not null default 'ПОС',          -- канал: ПОС, ГИС ЖКХ, ЦУР, почта, ввод вручную
    received date not null,
    subject text, subsubject text, municipality text,
    house_id bigint references houses (id), address text,
    applicant text, description text not null, answer text,
    apartment text,
    problem_code text, problem_by text,          -- тип проблемы и кто определил: правила, модель, инспектор
    problem_about text,                          -- суть для письма от модели
    is_open boolean not null default false,
    assignee int references inspectors (id),
    -- этап: «admin» — у администратора (запросы в УК и администрацию, ожидание ответов),
    -- «inspector» — передано инспектору, только такие видны в его очереди и в «Моём дне»
    stage text not null default 'admin' check (stage in ('admin', 'inspector')),
    closed_at date
);
create index if not exists appeals_house on appeals (house_id, received desc);
create index if not exists appeals_open on appeals (assignee) where is_open;
create index if not exists appeals_stage on appeals (stage) where is_open;
create index if not exists appeals_applicant on appeals (house_id, applicant);
-- по дню поступления: поиск дублей при загрузке файла и поступления по дням
create index if not exists appeals_received on appeals (received);

-- Рассчитанное состояние открытых обращений. Пересчитывается при событии и раз в сутки.
create table if not exists appeal_state (
    appeal_id bigint primary key references appeals (id) on delete cascade,
    as_of date not null,
    score int not null, severity int not null, days_left int not null,
    reasons jsonb not null,
    uk_status text not null default 'нет запроса',
    citizen_status text not null default 'нет ответа',
    uk_due date, knm_date date,
    -- срок инспектора: к этой дате нужно организовать контрольное мероприятие; пусто только у строк,
    -- посчитанных до появления срока (сервер при запуске добавляет колонку и досчитывает открытые обращения)
    inspect_due date,
    -- цепочка «КНМ → предписание → проверка»: см. db/chain.sql
    chain_status text not null default 'нет',
    presc_number text, presc_deadline date, presc_check date
);
create index if not exists appeal_state_score on appeal_state (score desc, appeal_id);

-- Журнал действий: из него получаются статусы, сроки и лента в карточке дома.
create table if not exists events (
    id bigserial primary key,
    appeal_id bigint references appeals (id) on delete cascade,
    house_id bigint references houses (id),
    type text not null,
    payload jsonb not null default '{}',
    author int references inspectors (id),
    event_date date not null,
    due_date date,
    created_at timestamptz not null default now()
);
create index if not exists events_appeal on events (appeal_id, id);
create index if not exists events_house on events (house_id, event_date desc);
create index if not exists events_due on events (due_date) where due_date is not null;

-- Дела из реестра жилищного надзора (без ФИО).
create table if not exists cases (
    id bigserial primary key,
    case_date date, article text, org_name text, uk_inn text references companies (inn),
    house_id bigint references houses (id), address text,
    trigger text, decision text, fine numeric, paid numeric, inspector int references inspectors (id)
);
create index if not exists cases_house on cases (house_id, case_date desc);
create index if not exists cases_uk on cases (uk_inn, case_date desc);

-- Предписания. В прототипе демо-данные: is_demo = true.
create table if not exists prescriptions (
    id text primary key, number text,
    house_id bigint references houses (id), uk_inn text references companies (inn),
    violation_type text, requirement text,
    issued_date date, deadline_date date, check_date date, status text,
    inspector int references inspectors (id), is_demo boolean not null default true,
    appeal_id bigint references appeals (id) on delete set null   -- обращение, из которого выдано; у демонстрационных пусто
);
create index if not exists prescriptions_house on prescriptions (house_id, deadline_date);
create index if not exists prescriptions_appeal on prescriptions (appeal_id);
create index if not exists prescriptions_check on prescriptions (check_date);

-- Очередь заданий для модели: обработчик берёт строки со статусом «новое».
create table if not exists jobs (
    id bigserial primary key,
    kind text not null, appeal_id bigint references appeals (id) on delete cascade,
    status text not null default 'новое',
    created_at timestamptz not null default now(), started_at timestamptz, finished_at timestamptz,
    result jsonb, error text
);
create index if not exists jobs_new on jobs (id) where status = 'новое';
