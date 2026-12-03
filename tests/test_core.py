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
