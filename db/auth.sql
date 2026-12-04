create table if not exists auth_accounts (
    login text primary key,
    name text not null,
    password_hash text,
    role text not null check (role in ('inspector', 'manager', 'admin')),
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
