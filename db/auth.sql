create table if not exists auth_accounts (
    login text primary key,
    name text not null,
    password_hash text,
    role text not null check (role in ('inspector', 'manager')),
    inspector_id int,
    demo boolean not null default false,
    esia_subject text unique,
    login_attempts int not null default 0,
    login_window timestamptz not null default now(),
    check ((role = 'inspector') = (inspector_id is not null))
);

create table if not exists auth_sessions (
    token_hash bytea primary key,
    login text not null references auth_accounts(login) on delete cascade,
    expires_at timestamptz not null
);
create index if not exists auth_sessions_expiry on auth_sessions(expires_at);

create table if not exists auth_esia_states (
    token_hash bytea primary key,
    expires_at timestamptz not null
);

-- Роли «admin» больше нет: убрать её учётные записи и разрешение из базы, созданной раньше.
delete from auth_accounts where role not in ('inspector', 'manager');
alter table auth_accounts drop constraint if exists auth_accounts_role_check;
alter table auth_accounts add constraint auth_accounts_role_check check (role in ('inspector', 'manager'));
