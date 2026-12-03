"""Настройки из файла .env в корне проекта и из переменных окружения (переменные окружения важнее)."""
import os

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))


def load_env(path: str = os.path.join(ROOT, ".env")) -> None:
    if not os.path.exists(path):
        return
    for line in open(path, encoding="utf-8"):
        line = line.strip()
        if line and not line.startswith("#") and "=" in line:
            k, v = line.split("=", 1)
            os.environ.setdefault(k.strip(), v.strip().strip('"').strip("'"))


def get(name: str, default: str = "") -> str:
    return os.environ.get(name, default)


def get_float(name: str):
    try:
        return float(os.environ[name])
    except (KeyError, ValueError):
        return None
