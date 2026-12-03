"""Подключение к базе. Адрес берётся из переменной DATABASE_URL."""
import os

import psycopg
from psycopg.rows import dict_row

DEFAULT_URL = "postgresql://kant@127.0.0.1:54329/inspector"


def url() -> str:
    return os.environ.get("DATABASE_URL", DEFAULT_URL)


def connect(**kw):
    return psycopg.connect(url(), row_factory=dict_row, **kw)
