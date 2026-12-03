"""Тип проблемы по тексту обращения: правила из config/problem_types.json.

Работает без нейросети. Модель, если подключена, может заменить результат (см. core/llm.py),
но приоритет считается и без неё.
"""
import json
import os
import re

CONFIG_PATH = os.path.join(os.path.dirname(os.path.dirname(os.path.abspath(__file__))), "config", "problem_types.json")


class ProblemTypes:
    def __init__(self, path: str = CONFIG_PATH):
        self.cfg = json.load(open(path, encoding="utf-8"))
        self.types = self.cfg["types"]
        self.by_code = {t["code"]: t for t in self.types}
        self._rx = [(t, re.compile("|".join("(?:%s)" % p for p in t["patterns"]))) for t in self.types]
        self.weights = self.cfg["weights"]
        self.severity_labels = {int(k): v for k, v in self.cfg["severity_labels"].items()}

    @staticmethod
    def _norm(text: str) -> str:
        return re.sub(r"\s+", " ", (text or "").lower().replace("ё", "е"))

    def classify(self, text: str, subsubject: str = "") -> dict:
        """Возвращает описание типа: код, название, тяжесть, норматив и то, по чему тип определён."""
        t = self._norm(text)
        for typ, rx in self._rx:
            m = rx.search(t)
            if m:
                return self._describe(typ, "текст", m.group(0))
        fb = dict(self.cfg["fallback"])
        fb["label"] = subsubject or "Иное"
        return self._describe(fb, "тема", "")

    def describe(self, code: str, subsubject: str = "") -> dict:
        if code in self.by_code:
            return self._describe(self.by_code[code], "сохранено", "")
        fb = dict(self.cfg["fallback"])
        fb["label"] = subsubject or "Иное"
        return self._describe(fb, "тема", "")

    def _describe(self, typ: dict, matched_by: str, fragment: str) -> dict:
        return {
            "code": typ["code"],
            "label": typ.get("label", ""),
            "severity": typ["severity"],
            "severity_in_season": typ.get("severity_in_season"),
            "season": typ.get("season"),
            "perishable": bool(typ.get("perishable")),
            "norm_days": typ.get("norm_days"),
            "norm_verified": bool(typ.get("norm_verified")),
            "norm_text": typ.get("norm_text") or "",
            "norm_source": self.cfg["norm_sources"].get(typ.get("norm_source") or "", ""),
            "apartment": bool(typ.get("apartment")),
            "matched_by": matched_by,
            "matched_fragment": fragment,
            "request": typ.get("request") or self.cfg["fallback"]["request"],
        }


def in_season(season, month: int) -> bool:
    """season = [месяц начала, месяц конца], может переходить через Новый год."""
    if not season:
        return False
    a, b = season
    return a <= month <= b if a <= b else (month >= a or month <= b)
