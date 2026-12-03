"""Проверка ядра без базы."""
from datetime import date

from core.address import norm_house, norm_street, street_type, territory_of
from core.anonymize import leaks, scrub
from core.letters import uk_request
from core.priority import score
from core.problems import ProblemTypes
from core.route import best_order

T = ProblemTypes()


def test_address():
    assert norm_street("ул. Ю.Гагарина") == norm_street("ул. Ю. Гагарина") == "гагарина"
    assert street_type("пр-кт Мира") == "проспект" and street_type("ул. Мира") == "улица"
    assert norm_house("37А") == (37, 37, "а") and norm_house("10-14") == (10, 14, "") and norm_house("2, к. 1") == (2, 2, "к1")
    assert territory_of("р-н. Гурьевский", "г. Гурьевск") == "Гурьевский"
    assert territory_of("Советский проспект д. 196 Калининград") == "Городской"


def test_problem_types():
    cases = {"течёт крыша в двух комнатах": "roof_leak", "нет отопления, батареи холодные": "no_heating",
             "Лифт не работает третий день": "lift", "в подвале прорвало трубу": "flood", "не чистят снег, наледь у подъезда": "snow_ice",
             "в подъезде не убирают уже месяц": "cleaning", "не могу дозвониться до диспетчера": "topic"}
    for text, code in cases.items():
        assert T.classify(text, "Иное")["code"] == code, text


def test_one_roof_beats_seven_dirty_entrances():
    """Слова эксперта: одна жалоба на текущую крышу важнее семи жалоб на грязь в подъезде."""
    today = date(2026, 11, 17)
    roof = score(T.classify("течёт крыша", ""), date(2026, 11, 16), today, {}, T)
    dirt = score(T.classify("в подъезде грязь, не убирают", ""), date(2026, 11, 16), today, {"other_applicants": 6}, T)
    assert roof["score"] > dirt["score"]


def test_fresh_heating_beats_old_billing_question():
    today = date(2026, 11, 17)
    heat = score(T.classify("нет отопления", ""), today, today, {}, T)
    bill = score(T.classify("прошу сделать перерасчёт", ""), date(2026, 10, 20), today, {}, T)
    assert heat["score"] > bill["score"]


def test_anonymize_and_letter():
    src = "Я, Петрова Анна Сергеевна, ул. Садовая, 7, кв. 12. Нет отопления. Телефон +7 (900) 111-22-33, почта anna@example.ru, паспорт 2700 123456"
    s = scrub(src)
    assert s["apartment"] == "12" and not leaks(s["text"], allow_apartment=False)
    for bad in ("Петрова", "900", "example.ru", "123456"):
        assert bad not in s["text"]
    p = T.classify(s["text"], "")
    letter = uk_request(p, "ул. Садовая, д. 7", s["apartment"], {"name": "ООО «Пример»"}, date(2026, 11, 17))
    assert "кв. 12" in letter["body"] and letter["check"] == [] and letter["due_date"] == "2026-11-20"
    cleaning = uk_request(T.classify("не убирают подъезд", ""), "ул. Садовая, д. 7", "12", None, date(2026, 11, 17))
    assert "кв." not in cleaning["body"]


def test_route_returns_all_points():
    r = best_order((54.71, 20.51), [(54.72, 20.50), (54.70, 20.45), (54.74, 20.55), (54.71, 20.52)])
    assert sorted(r["order"]) == [0, 1, 2, 3] and r["km"] > 0


def test_house_fits_keeps_different_houses_apart():
    from core.address import house_fits, norm_house, short_registry_address, split_appeal_address
    whole = norm_house("52-62")
    assert house_fits(norm_house("54"), whole) == "диапазон"
    assert house_fits(norm_house("55"), whole) is None       # нечётная сторона улицы
    assert house_fits(norm_house("59А"), whole) is None      # дом с литерой — отдельный дом
    assert house_fits(norm_house("46Б"), norm_house("46")) is None
    assert house_fits(norm_house("46"), norm_house("46")) == "точное"
    assert house_fits(norm_house("57-59"), norm_house("57-61")) == "диапазон"
    assert short_registry_address("236008, Калининградская обл, г. Калининград, ул. А.Невского, д. 137-143") == "ул. А.Невского, д. 137-143"
    assert short_registry_address("238420, Калининградская обл, р-н. Багратионовский, г. Багратионовск, ул. Багратиона, д. 8") == "г. Багратионовск, ул. Багратиона, д. 8"
    assert split_appeal_address("г. Багратионовск, ул. Багратиона, д. 8") == ("ул. Багратиона", "8")
    assert split_appeal_address("Гайдара 90") == ("Гайдара", "90")          # адрес набран от руки
    assert norm_house("90, кв. 32") == (90, 90, "")                          # квартира в номер дома не входит


# --- вторая версия: правила из docs/api.md без базы

def test_uk_short_name_as_in_contract():
    from core.steps import uk_short_name
    assert uk_short_name('ООО "УК "БалтДом"') == "УК БалтДом" and uk_short_name("ООО «УКЛР»") == "УКЛР"
    assert uk_short_name('МУП "ЖЭУ № 7"') == "ЖЭУ № 7" and uk_short_name('ООО " Дом - Сервис "') == "Дом - Сервис"
    assert uk_short_name('ООО"УК Калининграднефтестрой"') == "УК Калининграднефтестрой"
    assert uk_short_name('ТСЖ "Кленовое"') == "ТСЖ Кленовое" and uk_short_name("МПК Восток") == "МПК Восток"      # убираются только формы из договора


def test_brief_takes_first_matching_rule():
    from core.steps import brief
    reasons = [{"text": "первая"}, {"text": "вторая"}, {"text": "третья"}]
    row = {"knm_date": None, "uk_status": "нет запроса", "uk_due": None, "house_id": 5, "uk_inn": "39", "reasons": reasons}
    assert brief(row) == {"kind": "reason", "text": "вторая"} and brief(row | {"reasons": reasons[:1]}) == {"kind": "reason", "text": "первая"}
    assert brief(row, house_pending=True) == {"kind": "flag", "text": "По дому уже отправлен запрос в УК"}
    assert brief(row | {"uk_inn": None}, house_pending=True)["text"] == "Управляющая компания не найдена"
    assert brief(row | {"house_id": None, "uk_inn": None}, house_pending=True)["text"] == "Номер дома не указан"
    assert brief(row | {"house_id": None, "uk_status": "письмо направлено"}) == {"kind": "state", "text": "В УК направлено информационное письмо"}
    assert brief(row | {"uk_status": "не устранено"})["text"] == "УК ответила: не устранено"
    waiting = row | {"uk_status": "ждём ответ", "uk_due": date(2026, 11, 19), "house_id": None}
    assert brief(waiting, sent=date(2026, 11, 14)) == {"kind": "state", "text": "Запрос в УК отправлен 14.11 · ждём до 19.11"}
    assert brief(waiting | {"uk_status": "ответа нет, срок вышел"})["text"] == "УК не ответила в срок (до 19.11)"
    assert brief(waiting | {"knm_date": date(2026, 12, 1)}) == {"kind": "state", "text": "Проверка назначена на 01.12"}


def test_next_step_takes_first_matching_rule():
    from core.steps import next_step
    uk, due = {"name": 'ООО "УК "БалтДом"'}, date(2026, 11, 19)
    state = {"uk_status": "нет запроса", "citizen_status": "нет ответа", "uk_due": None, "knm_date": None}
    other = {"id": 7, "same_problem": True, "uk_status": "ответа нет, срок вышел"}

    def code(st, uk=uk, related=()):
        return next_step(state | st, uk, list(related), date(2026, 12, 16))["code"]
    assert next_step(state, uk, [], due)["title"] == "Запросить управляющую компанию «УК БалтДом»"
    assert code({}) == "uk_request" and code({}, uk=None) == "choose_uk" and code({}, uk=None, related=[other]) == "choose_uk"
    assert code({}, related=[other]) == "citizen_answer" and code({}, related=[other | {"same_problem": False}]) == "uk_request"
    assert code({}, related=[other | {"uk_status": "устранено"}]) == "uk_request"
    assert code({"uk_status": "ждём ответ", "uk_due": due}) == "uk_answered"
    assert code({"uk_status": "ждём ответ", "uk_due": due, "knm_date": due}) == "uk_answered"
    assert code({"uk_status": "ответа нет, срок вышел", "uk_due": due}) == "knm_planned"
    assert code({"uk_status": "ответа нет, срок вышел", "uk_due": due, "knm_date": due}) == "citizen_answer"
    assert code({"uk_status": "не устранено"}) == "knm_planned" and code({"uk_status": "не устранено", "knm_date": due}) == "citizen_answer"
    assert code({"uk_status": "устранено"}) == code({"uk_status": "письмо направлено"}) == "citizen_answer"
    assert next_step(state | {"uk_status": "устранено"}, uk, [], date(2026, 12, 16))["why"] == "Срок ответа — до 16.12."
    assert all(code({"uk_status": s, "uk_due": due, "citizen_status": "итоговый ответ"}, uk=None) == "closed"
               for s in ("нет запроса", "ждём ответ", "ответа нет, срок вышел", "не устранено", "устранено", "письмо направлено"))


def test_plan_moves_like_the_load_mockup():
    """Числа из макета «Нагрузка»: 468 обращений у 20 специалистов, пятеро перегружены."""
    from core.workload import plan
    opened = {16: 38, 4: 33, 3: 32, 18: 32, 13: 31, 17: 25, 5: 24, 9: 24, 15: 22, 1: 21, 10: 21, 19: 21, 20: 21, 6: 20, 7: 20, 8: 18, 11: 18, 2: 17, 12: 16, 14: 14}
    movable = {i: [{"id": i * 100 + k} for k in range(n)] for i, n in opened.items()}
    res = plan(opened, movable)
    assert res["limit"] == 27 and res["from"] == [16, 4, 3, 18, 13] and len(res["moves"]) == 31 and res["after"] == {"min": 21, "max": 27}
    assert [m["to"] for m in res["moves"][:7]] == [14, 14, 12, 14, 2, 12, 14]            # меньше всех открытых, при равенстве — меньший номер
    assert [m["appeal"]["id"] for m in res["moves"][:11]] == [1600 + k for k in range(11)] and res["moves"][11]["from"] == 4
    # передавать нечего — перегруженный остаётся как был и в from не попадает
    res = plan(opened, movable | {16: [], 4: movable[4][:2]})
    assert res["from"] == [4, 3, 18, 13] and res["after"]["max"] == 38 and sum(m["from"] == 4 for m in res["moves"]) == 2
    # limit = ceil(1.15 × среднее) без ошибки округления: 1.15 × 20 — ровно 23
    assert plan({1: 40, 2: 0}, {})["limit"] == 23 and plan({1: 24, 2: 23, 3: 13}, {})["limit"] == 23
    assert plan({}, {}) == {"limit": 0, "moves": [], "from": [], "after": {"min": 0, "max": 0}}
    assert plan({1: 5}, {1: [{"id": 1}]})["moves"] == []


def test_read_table_csv():
    import pytest
    from core import intake
    from core.intake import BadFile, TooLarge, cell, dup_key, parse_date, read_table
    text = ' Description ;ADDRESS;Appeal Date;лишний\r\n"Течёт крыша; вода в квартире";ул. Садовая, д. 7;16.11.2026;x\r\n\r\n;;;\r\n;ул. Садовая, д. 7;;\r\n'
    for data in (text.encode("cp1251"), text.encode("utf-8"), text.encode("utf-8-sig")):
        columns, rows = read_table("Новые.CSV", data)
        assert columns == ["description", "address", "appeal_date"] and len(rows) == 2          # пустые строки не считаются
        assert rows[0] == {"description": "Течёт крыша; вода в квартире", "address": "ул. Садовая, д. 7", "appeal_date": "16.11.2026"}
        assert cell(rows[1]["description"]) == "" and rows[1]["address"] == "ул. Садовая, д. 7"
    assert read_table("a.csv", "description,address\n\"Нет света, темно\",\n".encode())[1] == [{"description": "Нет света, темно", "address": ""}]
    assert read_table("a.csv", b"description\n" + b"x\n" * intake.MAX_ROWS)[1][-1] == {"description": "x"}
    for name, data, error in (("a.csv", b"description\n" + b"x\n" * (intake.MAX_ROWS + 1), TooLarge), ("a.csv", b"text,address\n1,2\n", BadFile),
                              ("a.csv", b"", BadFile), ("a.csv", b"\n\n", BadFile), ("a.doc", b"description\nx\n", BadFile), ("a.xlsx", b"description\nx\n", BadFile)):
        with pytest.raises(error):
            read_table(name, data)
    assert parse_date("2026-11-16") == parse_date("16.11.2026") == parse_date("2026-11-16T09:30:00") == parse_date(date(2026, 11, 16)) == date(2026, 11, 16)
    assert parse_date("") is None and parse_date(None) is None and parse_date("вчера") is None and parse_date("31.02.2026") is None
    assert cell(None) == cell(float("nan")) == cell("  ") == "" and cell(27701000.0) == "27701000" and cell(" а ") == "а"
    assert dup_key(date(2026, 11, 16), None, None, " текст\n") == dup_key(date(2026, 11, 16), " ", "", "текст")
    assert dup_key(date(2026, 11, 16), "Иванов", "", "текст") != dup_key(date(2026, 11, 16), "Петров", "", "текст")


def test_ministry_topics_are_the_loader_topics():
    """Список тем жилищного надзора один и тот же при первой загрузке базы и при загрузке файлом."""
    import ast, os, re
    from core.intake import MINISTRY_TOPICS
    src = open(os.path.join(os.path.dirname(os.path.dirname(os.path.abspath(__file__))), "scripts", "load_db.py"), encoding="utf-8").read()
    assert ast.literal_eval(re.search(r"^MINISTRY_TOPICS = (\(.*?\))$", src, flags=re.S | re.M).group(1)) == MINISTRY_TOPICS
