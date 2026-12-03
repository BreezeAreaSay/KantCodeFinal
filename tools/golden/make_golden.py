"""«Золотые» ответы Python-модулей core/ для сверки с переносом на Rust (crates/domain).

Запуск из корня рабочей копии:

    python tools/golden/make_golden.py            # оба набора
    python tools/golden/make_golden.py --small    # выдуманные входы -> crates/domain/tests/golden/ (в git)
    python tools/golden/make_golden.py --big      # настоящие данные и 40 тысяч случайных строк -> data/derived/golden/ (не в git)

Формат: файл на функцию, строка на случай: {"in": вход, "out": ответ Python}. Тесты Rust сравнивают
свой JSON со строкой "out" байт в байт, поэтому здесь важны порядок ключей и запись без пробелов.
Большой набор строится из data/raw/appeals.parquet и справочников; тексты обращений распространять нельзя.
"""
import argparse
import csv
import json
import os
import random
import struct
import sys
from datetime import date, timedelta

ROOT = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
sys.path.insert(0, ROOT)

from core.address import (house_fits, norm_house, norm_street, short_registry_address, split_appeal_address,  # noqa: E402
                          split_registry_address, street_key, street_type, territory_of)
from core.anonymize import extract_apartment, leaks, scrub  # noqa: E402
from core.letters import add_workdays, citizen_answer, info_letter, uk_request  # noqa: E402
from core.priority import score  # noqa: E402
from core.problems import ProblemTypes, in_season  # noqa: E402
from core.route import best_order, km  # noqa: E402

T = ProblemTypes()
SMALL_DIR = os.path.join(ROOT, "crates", "domain", "tests", "golden")
BIG_DIR = os.path.join(ROOT, "data", "derived", "golden")


def _d(s):
    return date.fromisoformat(s) if s else None


def _house(x):
    return tuple(x) if x is not None else None


def _problem(x):
    """Тип проблемы задан либо целиком ("problem"), либо кодом и темой ("describe")."""
    return x["problem"] if "problem" in x else T.describe(*x["describe"])


def _brief(p):
    return [p["code"], p["label"], p["matched_by"], p["matched_fragment"]]


def _citizen(x):
    try:
        return citizen_answer(x["kind"], x["address"], x["uk_name"], knm_date=_d(x["knm_date"]),
                              prescription_deadline=_d(x["prescription_deadline"]))
    except ValueError:
        return {"error": "ValueError"}


def _text_checks(t):
    s = scrub(t)
    return [s, leaks(t, False), leaks(t, True), extract_apartment(t), leaks(s["text"], False)]


def _appeal_address(a):
    street, house = split_appeal_address(a)
    return [[street, house], norm_street(street), street_type(street), street_key(street), norm_house(house),
            norm_street(a), street_type(a), norm_house(a), extract_apartment(a)]


def _registry_address(a):
    area, settlement, street, house = split_registry_address(a)
    return [[area, settlement, street, house], short_registry_address(a), territory_of(area, settlement), territory_of(a),
            norm_street(street), street_type(street), street_key(street), norm_house(house)]


def _noise(t):
    return [norm_street(t), street_type(t), street_key(t), norm_house(t), list(split_appeal_address(t)),
            list(split_registry_address(t)), short_registry_address(t), territory_of(t)]


# имя файла -> как из входа получить ответ; тот же список разбирает crates/domain/tests/common/mod.rs
CALLS = {
    "norm_street": norm_street,
    "street_type": street_type,
    "street_key": street_key,
    "norm_house": norm_house,
    "house_fits": lambda x: house_fits(_house(x[0]), _house(x[1])),
    "split_appeal_address": split_appeal_address,
    "split_registry_address": split_registry_address,
    "short_registry_address": short_registry_address,
    "territory_of": lambda x: territory_of(*x),
    "classify": lambda x: T.classify(x[0], x[1]),
    "classify_brief": lambda x: _brief(T.classify(x[0], x[1])),
    "describe": lambda x: T.describe(x[0], x[1]),
    "in_season": lambda x: in_season(x[0], x[1]),
    "score": lambda x: score(_problem(x), _d(x["appeal_date"]), _d(x["today"]), x["ctx"], T),
    "scrub": scrub,
    "leaks": lambda x: leaks(x[0], x[1]),
    "extract_apartment": extract_apartment,
    "uk_request": lambda x: uk_request(_problem(x), x["address"], x["apartment"], x["uk"], _d(x["today"]), x["answer_days"],
                                       about=x["about"]),
    "info_letter": lambda x: info_letter(_problem(x), x["address"], x["uk"], about=x["about"]),
    "citizen_answer": _citizen,
    "add_workdays": lambda x: add_workdays(_d(x[0]), x[1]).isoformat(),
    "best_order": lambda x: best_order(tuple(x["start"]), [tuple(p) for p in x["pts"]]),
    "km_bits": lambda x: struct.unpack("<Q", struct.pack("<d", km(x[0], x[1])))[0],
    # сборные проверки большого набора: один вход, несколько функций
    "text_checks": _text_checks,
    "appeal_address": _appeal_address,
    "registry_address": _registry_address,
    "address_noise": _noise,
}


def _csv_column(path, column):
    with open(path, encoding="utf-8", newline="") as f:
        return [row[column] for row in csv.DictReader(f)]


def _unique(items):
    return list(dict.fromkeys(items))


def write(folder, name, inputs):
    """name — функция из CALLS; после точки может идти пометка набора: «text_checks.fuzz»."""
    os.makedirs(folder, exist_ok=True)
    call = CALLS[name.split(".")[0]]
    path = os.path.join(folder, name + ".jsonl")
    with open(path, "w", encoding="utf-8", newline="\n") as f:
        for x in inputs:
            f.write(json.dumps({"in": x, "out": call(x)}, ensure_ascii=False, separators=(",", ":")) + "\n")
    print(f"{os.path.relpath(path, ROOT)}: {len(inputs)}")


# ---------------------------------------------------------------------------------------------------
# Маленький набор: всё выдумано.

STREETS = [
    "ул. Ю.Гагарина", "ул. Ю. Гагарина", "пр-кт Мира", "ул. Мира", "Ленинский пр-кт", "проспект Победы", "пр-т Калинина",
    "просп. Московский", "пер. Зелёный", "переулок Кирпичный", "б-р Солнечный", "бульвар Л. Шевцовой", "пл. Победы",
    "площадь Василевского", "наб. Адмирала Трибуца", "набережная Петра Великого", "ш. Балтийское", "Балтийское шоссе",
    "проезд Озёрный", "пр-д Лучистый", "мкр. Южный", "микрорайон Сельма", "туп. Транспортный", "тупик Заводской",
    "аллея Смелых", "кв-л Чкаловск", "квартал Северный", "тер. СНТ Победа", "снт Ромашка", "УЛ. КРАСНАЯ", "улица Ёлочная",
    "ул.Чайковского", "ул «Садовая»", "ул. 'Новая'", "ул. \"Старая\"", "ул. 9 Апреля", "ул. 1812 года", "ул. А.Невского",
    "ул. Александра Невского", "ул. Генерал-лейтенанта Озерова", "ул. К.Маркса", "Маршала Борзова", "", None, "   ", "ул.",
    "ш", "Ш. Космонавтов", "ул. У. Громовой", "пер. 2-й Лесной", "ул. Б.Хмельницкого", "г. Светлогорск, ул. Ленина",
    "ул,Ленина", "ул. Ленина,", "Советский пр-кт", "проспект Мира\n", "ул.\tГорького", "ул. Д. Донского", "пл Победы",
    "наб.Ген.Карбышева", "Московский пр", "ул. Улица", "улица Переулок", "Пр-кт. Советский", "пр-кт.Мира", "пер.Грига",
    "ул. Мкр. Северный", "ул. Шоссейная", "шоссе", "Набережная ул.", "ул. Туполева", "тупик", "ул_Садовая", "ул. Я",
    "ул. И. И. Иванова-Петрова", "  Ул.   Тихая  ", "ул. Тихая ", "ул.\x1cТихая", "б-р. Франца Лефорта", "улица",
]

HOUSES = [
    "37А", "10-14", "2, к. 1", "д. 37А", "дом 5", "Д.12", "№ 7", "N 15", "д. № 3", "12/3", "12/14", "10–14", "5 корп. 2",
    "5 корпус 2", "5к2", "7 стр. 1", "7 строение 3", "14 лит. А", "14 литера Б", "14 литер В", "90, кв. 32", "90 кв 32",
    "90, квартира 5", "15, оф. 3", "15, офис 12", "8, пом. II", "8, помещение 4", "3, под. 2", "3, подъезд 1", "120-190",
    "14-10", "1А-5Б", "10а-12б", "0", "007", "", None, "б/н", "дом", "abc", "12 а", "12-а", "_5", "__12б", "17 «А»",
    "17\"А\"", "25, к 3, кв 7", "25а/1", "44 E", "44ё", "д.5,кв.7", "5\n", "5, кв. 7\n", "5, кв. 7\nподъезд 2", "д. 3 – 5",
    "33 к1 стр2", "№12-№14", "１２", "٣٤а", "12-72", "12-73", "100-160", "59А", "46Б", "52-62", "57-61", "2а к1", "2 к. 1а",
    "д 8 корп 3 лит А", "ДОМ № 21Б", "21-б", "21/23", "  19  ", "19,", ",19", "19.", "д.", "корпус 2", "5 5", "5-", "-5",
    "5/", "13 кв.5", "13кв5", "13, кв", "13, пом", "13, оф.7, кв. 2", "6 подъезд 3", "6под3", "7 литера", "7а стр. 2 к. 4",
]

FIT_HOUSES = ["54", "55", "59А", "52-62", "46", "46Б", "57-59", "57-61", "10-14", "11-15", "12-16", "16-20", "11", "12",
              "10-15", "2к1", "2", "8-8", "8", "14-10", None]

APPEAL_ADDRESSES = [
    "ул. Гайдара, д. 90", "г. Багратионовск, ул. Багратиона, д. 8", "Гайдара 90", "ул. Гайдара 90а к1", "ул. Гайдара, 90",
    "ул. Гайдара д. 90", "ул. Гайдара, дом 90", "Гайдара дом 90", "ул Гайдара 90-92", "ул. Гайдара 90/2",
    "ул. Гайдара, д. 90, кв. 32", "ул. Гайдара 90 корп. 2", "ул. Гайдара 90, корпус 3", "ул. Гайдара, д.90",
    "ул. Гайдара,д. 90", "ул. Гайдара", "", None, "  ул. Гайдара 90  ", "90", "ул. 9 Апреля 5", "ул. 9 Апреля, д. 5",
    "пр-кт Мира, д. 10-14", "УЛ. ГАЙДАРА, Д. 90", "ул. Гайдара, д. 90\n", "ул. Гайдара, д. 90\nкв. 5", "Гайдара 90 а",
    "Гайдара 90Б", "Гайдара, 90 Б", "п. Малое Исаково, ул. Чехова, д. 17", "ул. Чехова, д. 17, п. Малое Исаково",
    "Чехова 17 к. 2", "Чехова 17к2", "Чехова 17, к 2", "Чехова ул., 17", "Чехова ул. д. 17", "ул. Чехова д.17", "ул.Чехова,17",
    "17 Чехова", "Чехова 17 кв 5", "ул. Д. Донского, д. 7", "ул. Чехова, д. ", "ул. Чехова, д.", ", д. 5", "д. 5",
    "Ёлочная 3ё", "ул. Ёлочная, д. 3Ё", "Чехова 17 – 19", "Чехова 17 / 2 а", "Чехова, дом  17", "ЧЕХОВА ДОМ 17", "Чехова.17",
    "г. Гусев, ул. Победы 12", "г. Гусев, Победы, 12 корп 1", "Чехова 17\n", "\tЧехова 17", "Чехова 17 КОРПУС 2",
    "Чехова 17, , к. 2", "Чехова 17 к.2 кв.3", "ул. Чехова, д. 17, д. 19", "ул. Чехова , д. 17", "ул. Чехова,  д.  17 ",
    "Советский пр-кт, д. 196", "пр-кт Советский 196", "пл. Победы, д. 1", "Победы пл 1", "наб. Адмирала Трибуца, д. 39-41",
]

REGISTRY_ADDRESSES = [
    "обл. Калининградская, г. Калининград, ул. Гайдара, д. 90",
    "236008, Калининградская обл, г. Калининград, ул. А.Невского, д. 137-143",
    "238420, Калининградская обл, р-н. Багратионовский, г. Багратионовск, ул. Багратиона, д. 8",
    "обл. Калининградская, р-н. Гурьевский, п. Малое Исаково, ул. Чехова, д. 17",
    "обл. Калининградская, р-н. Гурьевский, д. Ольховка, ул. Центральная, д. 3",
    "обл. Калининградская, р-н. Гурьевский, с. Ушаково, д. 5",
    "238580, Калининградская обл, пгт. Янтарный, ул. Советская, д. 70, к. 2",
    "г. Калининград, ул. Гайдара, д. 10, корп. 1, лит. А", "г. Калининград, пр-кт Мира, дом 5",
    "г Калининград, ул Гайдара, д 90", "Город Калининград, ул. Гайдара, д. 90",
    "район Зеленоградский, пос. Рыбачий, ул. Победы, д. № 12", "р-н Правдинский, х. Дальний, д. 1",
    "ст. Лесное, ул. Вокзальная, д. 2", "п. Заречный", "ул. Гайдара, д. 90", "Калининградская область, Калининград, Гайдара, 90",
    "", None, "236000", "д. 5", "г. Калининград", "г. Калининград, д. 5", "обл Калининградская, г. Светлый, ул. Советская, д. 1",
    "г. Советск, ул. Ленина, д. 3", "г. Калининград, Советский пр-кт, д. 196",
    "область Калининградская, р-н Гусевский, г. Гусев, ул. Победы, д. 1Б", "П. Заречный, ул. Лесная, д. 4",
    "п Заречный, ул. Лесная, д. 4", "п.Заречный, ул. Лесная, д.4", "пос. Заречный, ул. Лесная, дом 4",
    "посёлок Заречный, ул. Лесная, д 4, корпус 2", "поселок Заречный, Лесная, д. 4", "село Ушаково, ул. Победы, д. N 7",
    "дер. Ольховка, д. дом 3", "д. Ольховка, д. 3", "д. 3, д. Ольховка", "г. Калининград , ул. Гайдара , д. 90 ",
    "г. Калининград,ул. Гайдара,д. 90", "ГОРОД КАЛИНИНГРАД, УЛ. ГАЙДАРА, Д. 90", "236000,г. Калининград, ул. Гайдара, д. 90, кв. 5",
    "2360000, г. Калининград, ул. Гайдара, д. 90", "обл., г. Калининград, ул. Гайдара, д. 90",
    "Калининградская обл., г. Черняховск, ул. Ленина, д. 5-7", "г. Черняховск, ул. Областная, д. 2",
    "г.Калининград, ул. Гайдара, д. 90", "г. Калининград, ул. Гайдара, ул. Чехова, д. 1", "ул. Гайдара, г. Калининград, д. 90",
    "р-н. Гурьевский, г. Гурьевск, пер. Прудовый, д. 2а, п. 13", "г. Калининград, д. 49, тер. Поселок Южный-1",
    "г. Калининград\n, ул. Гайдара, д. 90", "г. Калининград, с. Ушаково, х. Дальний, ул. Новая, д. 1, стр. 2",
]

TERRITORY_PARTS = [
    ["р-н. Гурьевский", "г. Гурьевск"], ["Советский проспект д. 196 Калининград"], ["г. Советск"], ["", ""], [None, "г. Светлый"],
    ["Светловский городской округ"], ["Озёрский район"], ["ОЗЁРСК"], ["Калининградская область, г. Гусев"],
    ["обл. Калининградская"], ["г. Калининград"], ["пгт. Янтарный"], ["Зеленоградский муниципальный округ"],
    ["г. Пионерский"], ["Балтийск"], ["Гвардейский р-н"], ["г. Черняховск"], ["Неман"], ["Полесск"], ["Правдинск"], ["Славск"],
    ["Ладушкин"], ["Мамоново"], ["Нестеров"], ["Краснознаменск"], ["Светлогорск"], ["Багратионовск"], ["советская улица"],
    ["ул. Советская, г. Калининград"], ["Советского пр, Калининград"], [], ["Москва"], ["", "Калининград"],
    ["обл. Калининградская", "г. Калининград"], ["Калининградская обл"], ["Калининградской области г. Неман"],
    ["область Калининградская, Калининград"], ["Советский просп., Калининград"], ["советский  пр, калининград"],
    ["г. Гурьевск", "р-н. Зеленоградский"], ["р-н. Зеленоградский", "г. Гурьевск"], ["", "", "г. Озерск"], ["Светлый"],
    ["городской округ «Город Калининград»"], ["Гусевский городской округ"], ["гусь"], ["НЕМАНСКИЙ"], ["п. Янтарный"],
]

CLASSIFY_TEXTS = [
    "течёт крыша в двух комнатах", "нет отопления, батареи холодные", "Лифт не работает третий день",
    "в подвале прорвало трубу", "не чистят снег, наледь у подъезда", "в подъезде не убирают уже месяц",
    "не могу дозвониться до диспетчера", "прошу сделать перерасчёт", "в подъезде грязь, не убирают",
    "В квартире сильный запах газа, вызвали аварийную", "Утечка газа на кухне", "пахнет газом на площадке",
    "Искрит щиток на первом этаже", "бьёт током от батареи", "Бьет током в ванной", "горела проводка в подвале",
    "задымление в подъезде", "обрушился козырёк над входом", "падает штукатурка с потолка на лестнице",
    "отваливается плитка с фасада", "угроза жизни жильцов", "лёд с крыши падает на тротуар", "сосульки над входом",
    "затопило подвал, вода стоит неделю", "топит квартиру сверху", "заливает подъезд после дождя",
    "канализация течёт в подвале", "фекалии в подвале", "подвал затоплен", "течет с потолка",
    "протекает кровля над пятым этажом", "крыша протекает", "протечка кровли", "заливает с крыши", "потолок мокрый",
    "отсутствует отопление", "отключили отопление без предупреждения", "живём без тепла", "не топят вторую неделю",
    "холодные батареи", "батареи еле тёплые", "не дали тепло", "в квартире холодно", "нет горячей воды",
    "отключили холодную воду", "без воды третьи сутки", "нет ГВС", "вода не идёт", "нет электричества",
    "отключили свет в доме", "дом без света", "лифт стоит", "лифты отключены", "не работает лифт", "застряли в лифте",
    "засор канализации", "запах канализации в подъезде", "канализация забита", "воняет канализацией",
    "снег не убирают", "гололёд во дворе", "не посыпают дорожки", "сугробы у подъезда", "крысы в подвале",
    "мыши бегают", "тараканы от соседей", "блохи в подвале", "антисанитария", "не моют полы", "уборка не проводится",
    "мусор не вывозят", "не вывозят мусор", "нет освещения в подъезде", "не горит свет на этаже", "перегорела лампочка",
    "темно в подъезде", "ремонт подъезда не делали", "фасад в трещинах", "плесень на стенах", "дверь не закрывается",
    "неверные начисления", "пришла квитанция с долгом", "завышен тариф", "двойная оплата", "", None, "   \n\t ",
    "ПРОРВАЛО  ТРУБУ\nВ   ПОДВАЛЕ", "Нет\nотопления", "нет отопления", "шум от соседей по ночам",
    "парковка на газоне", "Течёт    крыша", "запах  газа", "лифт, который не работает", "тёплые батареи, спасибо",
    "грязные окна и запах газа", "перерасчёт за отопление, которого нет: нет отопления с октября",
]
CLASSIFY_SUBSUBJECTS = ["Иное", "", None, "Содержание общего имущества", "Плата за жилищно-коммунальные услуги"]

SCRUB_TEXTS = [
    "Я, Петрова Анна Сергеевна, ул. Садовая, 7, кв. 12. Нет отопления. Телефон +7 (900) 111-22-33, почта anna@example.ru, паспорт 2700 123456",
    "Звоните 8 900 111 22 33 после шести", "мой номер 89001112233", "тел. 8(4012)12-34-56", "тел. 55-66-77", "т. 555-66-77",
    "+79001112233", "+7-900-111-22-33", "+7 900 1112233.", "8-900-111-22-33,", "номер 8 (900) 111 22 33 и ещё 8 900 222 33 44",
    "дом 10-12-14 по улице", "код 123-45-67", "в 2023 году 12 05 23 числа", "почта ivan.petrov@mail.example",
    "пишите на Ivan_Petrov+dom@pochta.example.org.", "e-mail: дом@почта.рф", "@собака", "a@b", "a@b.c",
    "паспорт 2700 123456", "паспорт 2700123456", "серия 27 00 номер 123456", "СНИЛС 123-456-789 01", "снилс 123-456-78901",
    "лицевой счёт № 123456", "лицевого счета 5551234", "ЛИЦЕВОЙ СЧЁТ 42", "л/с 77712", "Л/С №123", "по лицевому счету №  9",
    "Петрова Анна Сергеевна", "Иванов Иван Иванович и Сидорова Мария Петровна", "Салтыков-Щедрин Михаил Евграфович",
    "Ильин Илья Ильич", "Алиев Вагиф Рашидоглы", "Кузьмина Анна Никитична", "улица Генерала Ивана Черняховского",
    "Управляющая Компания Балтийская", "Иванов И.И.", "И.И. Иванов", "Иванов И. И.", "И. И. Иванов", "директор Сидоров П.П. обещал",
    "А.С. Пушкин и М.Ю. Лермонтов", "данные [скрыто] и ещё [скрыто]", "[Скрыто]", "кв. 12", "кв 5", "квартира 7",
    "квартиры № 15", "кв.12а", "КВ. 3", "в квартире 45 холодно", "кв. №7", "квартиру 3 и квартиру 5", "кв.", "квартал 5",
    "кв-л 7", "Я , Иванов И.И. , живу в кв. 5 , дом 3 .", "текст ,, текст", "слово , . слово", "раз,  два ,три", ", ,", "а ,\n. б",
    "много     пробелов\t\tи табов", "  пробелы по краям  ", "строка\nвторая строка\n\nтретья", "", None, "   ", "\n",
    "Иванов Иван Иванович, тел. 8 900 111 22 33, кв. 5, почта a.b@c.example, л/с 12345, паспорт 2700 123456, [скрыто].",
    "Добрый день! В доме 5 по ул. Лесной не работает лифт.", "Прошу принять меры. С уважением, жильцы дома.",
    "счёт 40817810000000000001", "ИНН 390600000000", "вопрос № 123456 от 01.02.2026", "2026-11-17 12:30",
    "Анна Сергеевна Петрова", "Петрова А. С., кв 12", "ПЕТРОВА АННА СЕРГЕЕВНА", "петрова анна сергеевна",
    "Ёлкин Пётр Семёнович", "Римская-Корсакова Ольга Юрьевна", "тел.:+7(900)111-22-33;почта:x@y.example",
    "8 800 555 35 35", "88005553535", "8 4012 99 88 77", "112", "8 марта", "д. 8 900 м от остановки",
]

PROBLEM_REFS = [[t["code"], ""] for t in T.types] + [["topic", ""], [None, "Содержание общего имущества"], ["нет такого", None]]
CUSTOM_PROBLEMS = [
    # тяжесть в сезон ниже обычной, сезон через Новый год, норматив 0 без сверки, пустое название
    {"code": "x1", "label": "", "severity": 2, "severity_in_season": 1, "season": [11, 2], "perishable": True, "norm_days": 0,
     "norm_verified": False, "norm_text": "", "norm_source": "", "apartment": True, "matched_by": "текст", "matched_fragment": "",
     "request": {"about": "проверки", "questions": [], "attachments": "ничего"}},
    {"code": "x2", "label": "Долгий норматив", "severity": 0, "severity_in_season": 3, "season": [6, 8], "perishable": False,
     "norm_days": 21, "norm_verified": True, "norm_text": "21 сутки", "norm_source": "документ", "apartment": False,
     "matched_by": "сохранено", "matched_fragment": "",
     "request": {"about": "долгого ремонта", "questions": ["Один вопрос."], "attachments": "акт"}},
    {"code": "x3", "label": "Сезон в один месяц", "severity": 1, "severity_in_season": None, "season": [5, 5], "perishable": False,
     "norm_days": 102, "norm_verified": False, "norm_text": "", "norm_source": "", "apartment": True, "matched_by": "тема",
     "matched_fragment": "", "request": {"about": "разного", "questions": ["Первое.", "Второе."], "attachments": "фото"}},
]
CTXS = [
    {}, {"other_applicants": 6}, {"other_applicants": 1, "repeat_applicant": True}, {"other_applicants": 2, "uk_rating": 40},
    {"other_applicants": 3, "uk_rating": 41, "manual": 0}, {"other_applicants": 21, "manual": 15},
    {"prescription": {"same": True, "deadline": "2026-12-01"}}, {"prescription": {"same": False, "deadline": "2027-01-09"}},
    {"prescription": {"deadline": "2026-02-28"}, "repeat_applicant": False, "uk_rating": 0},
    {"other_applicants": None, "repeat_applicant": None, "prescription": None, "uk_rating": None, "manual": None},
    {"other_applicants": 11, "repeat_applicant": True, "prescription": {"same": True, "deadline": "2026-11-30"}, "uk_rating": 12,
     "manual": -20},
    {"other_applicants": 5, "manual": 4}, {"other_applicants": 111, "uk_rating": 100}, {"manual": 60}, {"manual": -5, "uk_rating": 39},
    {"other_applicants": 4, "repeat_applicant": True, "prescription": {"same": None, "deadline": "2026-06-01"}},
]
AGES = [0, 1, 2, 3, 5, 8, 11, 16, 21, 23, 26, 27, 29, 30, 31, 34, 41, 45, 52, 100, 131, -3, 365, 14, 22]
TODAYS = ["2026-11-17", "2026-07-15", "2026-01-05", "2026-03-31", "2026-04-30", "2026-10-01", "2026-05-20", "2026-12-31", "2028-02-29"]

LETTER_ADDRESSES = ["ул. Садовая, д. 7", "г. Гусев, ул. Победы, д. 12", "пр-кт Мира, д. 10-14", "", "ул. Лесная, д. 3, кв. 8",
                    "Гайдара 90"]
APARTMENTS = [None, "", "12", "5а", "0", "12", None, "7"]
UKS = [None, {}, {"name": "ООО «Пример»"}, {"name": "ООО «УК Дом»", "email": "uk@example.ru"}, {"name": None, "email": None},
       {"email": "only@example.org"}, {"inn": "3900000000", "name": "ТСЖ «Сосны»", "email": ""}]
ABOUTS = ["", "", "", "протечки кровли над квартирой", "неработающего лифта, о чём сообщил Иванов И.И.",
          "отсутствия отопления (тел. 8 900 111 22 33)", "затопления квартиры 15 в кв. 15", "уборки [скрыто] подъезда"]
ANSWER_DAYS = [3, 3, 1, 5, 0, 10, 2, -1]
LETTER_DAYS = ["2026-11-17", "2026-11-20", "2026-11-21", "2026-11-22", "2026-12-30", "2027-01-01", "2026-02-27", "2028-02-28"]
UK_NAMES = ["", "ООО «Пример»", "ООО \"УК Дом\"", "ТСЖ «Сосны»"]


def small():
    rng = random.Random(137)
    for name in ("norm_street", "street_type", "street_key"):
        write(SMALL_DIR, name, STREETS)
    write(SMALL_DIR, "norm_house", HOUSES)
    fit = [norm_house(h) for h in FIT_HOUSES]
    write(SMALL_DIR, "house_fits", [[a, b] for a in fit for b in fit])
    write(SMALL_DIR, "split_appeal_address", APPEAL_ADDRESSES)
    write(SMALL_DIR, "split_registry_address", REGISTRY_ADDRESSES)
    write(SMALL_DIR, "short_registry_address", REGISTRY_ADDRESSES)
    write(SMALL_DIR, "territory_of", TERRITORY_PARTS)
    write(SMALL_DIR, "classify", [[t, CLASSIFY_SUBSUBJECTS[i % len(CLASSIFY_SUBSUBJECTS)]] for i, t in enumerate(CLASSIFY_TEXTS)])
    write(SMALL_DIR, "describe", [[ref[0], sub] for ref in PROBLEM_REFS for sub in ("", "Содержание общего имущества", None)])
    write(SMALL_DIR, "in_season", [[season, month] for season in (None, [10, 4], [11, 3], [6, 8], [5, 5], [1, 12], [12, 1])
                                    for month in range(0, 14)])
    problems = [{"describe": ref} for ref in PROBLEM_REFS] + [{"problem": p} for p in CUSTOM_PROBLEMS]
    cases = []
    for i, p in enumerate(problems * 9):
        today = _d(TODAYS[(i * 5 + i // len(problems)) % len(TODAYS)])
        age = AGES[(i * 7 + i // len(problems)) % len(AGES)]
        cases.append(p | {"appeal_date": (today - timedelta(days=age)).isoformat(), "today": today.isoformat(),
                          "ctx": CTXS[(i * 3 + i // len(problems)) % len(CTXS)]})
    write(SMALL_DIR, "score", cases)
    write(SMALL_DIR, "scrub", SCRUB_TEXTS)
    write(SMALL_DIR, "leaks", [[t, allow] for t in SCRUB_TEXTS for allow in (False, True)])
    write(SMALL_DIR, "extract_apartment", SCRUB_TEXTS + APPEAL_ADDRESSES[:20])
    cases = []
    for i, p in enumerate(problems * 4):
        cases.append(p | {"address": LETTER_ADDRESSES[i % len(LETTER_ADDRESSES)], "apartment": APARTMENTS[(i * 3 + i // 7) % len(APARTMENTS)],
                          "uk": UKS[(i * 5) % len(UKS)], "today": LETTER_DAYS[(i * 3) % len(LETTER_DAYS)],
                          "answer_days": ANSWER_DAYS[(i + i // 11) % len(ANSWER_DAYS)], "about": ABOUTS[(i * 3 + i // 5) % len(ABOUTS)]})
    write(SMALL_DIR, "uk_request", cases)
    write(SMALL_DIR, "info_letter", [p | {"address": LETTER_ADDRESSES[i % len(LETTER_ADDRESSES)], "uk": UKS[(i * 3) % len(UKS)],
                                          "about": ABOUTS[(i * 5 + i // 3) % len(ABOUTS)]} for i, p in enumerate(problems * 2)])
    cases = []
    for i in range(60):
        kind = ("uk_letter_sent", "knm_planned", "prescription_active", "uk_letter_sent", "knm_planned", "prescription_active",
                "other", "", "UK_LETTER_SENT")[i % 9 if i >= 48 else i % 6]
        cases.append({"kind": kind, "address": LETTER_ADDRESSES[(i // 6) % len(LETTER_ADDRESSES)], "uk_name": UK_NAMES[(i // 3) % len(UK_NAMES)],
                      "knm_date": None if i % 4 == 0 else LETTER_DAYS[i % len(LETTER_DAYS)],
                      "prescription_deadline": None if i % 5 == 0 else LETTER_DAYS[(i * 3 + 1) % len(LETTER_DAYS)]})
    write(SMALL_DIR, "citizen_answer", cases)
    write(SMALL_DIR, "add_workdays", [[(date(2026, 11, 13) + timedelta(days=i * 3 % 17)).isoformat(), n]
                                       for i, n in enumerate([0, 1, 2, 3, 4, 5, 6, 7, 10, 15, 20, -1, -5, 3, 3, 3, 3, 3, 3, 3, 1, 1, 1, 1, 1, 1, 1,
                                                              250, 30, 9, 8, 11, 12, 13, 14, 2, 2, 2, 2, 2, 2, 2, 40, 60, 100])]
          + [["2024-02-28", 1], ["2024-02-29", 1], ["2027-12-31", 1], ["2026-12-31", 3], ["2026-01-01", 0]])
    start = [54.71, 20.51]
    sets = [[], [[54.72, 20.5]], [[54.72, 20.5], [54.7, 20.45], [54.74, 20.55], [54.71, 20.52]], [start], [start, start, start],
            [[54.72, 20.5], [54.72, 20.5]], [[54.7, 20.51], [54.72, 20.51]], [[54.71, 20.5], [54.71, 20.52]],
            [[54.71 + 0.01 * i, 20.51] for i in range(1, 8)], [[54.71, 20.51 + 0.01 * i] for i in range(7, 0, -1)],
            [[54.71 + 0.01 * (i % 3), 20.51 + 0.01 * (i // 3)] for i in range(9)],
            [[0.0, 0.0], [0.0, 179.9], [89.9, 0.0], [-89.9, 20.0], [0.0, -179.9]]]
    sets = [[[round(lat, 6), round(lon, 6)] for lat, lon in pts] for pts in sets]
    for n in list(range(2, 11)) * 4:
        sets.append([[round(rng.uniform(54.62, 54.80), 6), round(rng.uniform(20.30, 20.65), 6)] for _ in range(n)])
    write(SMALL_DIR, "best_order", [{"start": start if i % 5 else [54.95, 20.47], "pts": pts} for i, pts in enumerate(sets, 1)])
    pairs = [[start, start], [start, [54.72, 20.5]], [[54.72, 20.5], start], [[0.0, 0.0], [0.0, 180.0]], [[90.0, 0.0], [-90.0, 0.0]],
             [[54.71, 20.51], [54.71, 20.510001]], [[54.710001, 20.51], [54.71, 20.51]], [[55.75, 37.62], [54.71, 20.51]]]
    pairs += [[[round(rng.uniform(54.3, 55.3), 6), round(rng.uniform(19.6, 22.9), 6)] for _ in range(2)] for _ in range(52)]
    write(SMALL_DIR, "km_bits", pairs)


# ---------------------------------------------------------------------------------------------------
# Случайные строки из кусочков, на которых держатся шаблоны: ищут разницу между re в Python и regex в Rust.

ODD = ["\n", "\t", "\x1c", "\u00a0", "\u2028", "_", "²", "½", "\u0301", "\u200d", "\u200b", "\ufe0f", "１", "٣", "Ⓐ", "‿", "ё", "Ё", "é", "ß", "İ"]
ADDRESS_TOKENS = (
    "ул ул. улица пр-кт пр-т просп проспект пер пер. переулок б-р бульвар пл пл. площадь наб набережная ш ш. шоссе проезд пр-д мкр "
    "туп тупик аллея кв-л квартал тер снт д д. дом Д. ДОМ к к. корп корп. корпус стр стр. строение лит лит. литера литер кв кв. "
    "квартира оф оф. офис пом помещение под подъезд № n N г г. город Город п п. пос пос. поселок посёлок с с. село дер пгт х ст "
    "р-н р-н. район обл обл. область Калининград калининградская Калининградской Советский советск Гурьевск Светлый Озёрск "
    "Гайдара Мира Ю А я Невского Ленина 9 90 12 137 143 5 0 236008 1 2 61 а б В Г - – / , . ( ) « » \" ' пр"
).split(" ")
TEXT_TOKENS = (
    "+7 8 900 111 22 33 4012 55 66 77 ( ) - тел. телефон ivan petrov @ mail . ru example _ + почта Иванов Иван Иванович Петрова "
    "Анна Сергеевна Никитична Ильич Салтыков-Щедрин Рашидоглы И. И А. П. О.П. иванов АННА 2700 123456 123-456-789 01 паспорт "
    "лицевой лицевого счёт счета счёта л/с Л/С № [скрыто] [ ] скрыто кв кв. КВ. квартира квартиры квартиру квартир 12 5а 7Б , . ; "
    ": ! ? нет отопления течёт течет крыша запах запаха газа лифт не работает прорвало снег убирают грязь мусор лампочка тариф "
    "перерасчёт батареи холодные в подъезде подвал затоплен воды горячей без света засор наледь крысы фасад квитанция"
).split(" ")


def _fuzz_strings(rng, tokens, n, max_len):
    out = []
    for _ in range(n):
        parts = []
        for _ in range(rng.randrange(1, max_len)):
            parts.append(rng.choice(ODD) if rng.random() < 0.06 else rng.choice(tokens))
            parts.append(rng.choice(["", " ", " ", " ", ", ", ",", "  ", "\n", "."]) if rng.random() < 0.9 else rng.choice(ODD))
        out.append("".join(parts))
    return _unique(out)


def fuzz(folder, n):
    rng = random.Random(2026)
    addresses = _fuzz_strings(rng, ADDRESS_TOKENS, n, 9)
    texts = _fuzz_strings(rng, TEXT_TOKENS, n, 16)
    write(folder, "address_noise.fuzz", addresses)
    write(folder, "appeal_address.fuzz", addresses)
    write(folder, "registry_address.fuzz", addresses)
    write(folder, "text_checks.fuzz", texts)
    write(folder, "classify_brief.fuzz", [[t, ""] for t in texts])


# ---------------------------------------------------------------------------------------------------
# Большой набор: настоящие обращения и справочники.

def big():
    import pandas as pd

    rng = random.Random(137)
    df = pd.read_parquet(os.path.join(ROOT, "data", "raw", "appeals.parquet"))
    texts = df["description"].tolist()
    subs = df["subsubject"].tolist()
    dates = df["appeal_date"].tolist()
    addresses = _unique(df["address"].tolist())
    ref = os.path.join(ROOT, "data", "reference")
    registry = _unique(_csv_column(os.path.join(ref, "houses.csv"), "address")
                       + _csv_column(os.path.join(ref, "houses_catalog.csv"), "address")
                       + _csv_column(os.path.join(ref, "license_registry.csv"), "address"))
    with open(os.path.join(ref, "management_companies.csv"), encoding="utf-8", newline="") as f:
        uks = [{"name": r["name_short"] or None, "email": r["email"] or None} for r in csv.DictReader(f)]

    write(BIG_DIR, "classify_brief", [[t, s] for t, s in zip(texts, subs)])
    write(BIG_DIR, "classify", [[t, s] for t, s in list(zip(texts, subs))[::25]])
    unique_subs = _unique(subs)
    write(BIG_DIR, "describe", [[code, sub] for code in [t["code"] for t in T.types] + ["topic", None, "", "нет такого"]
                                for sub in unique_subs[:12] + ["", None]])
    unique_texts = _unique(texts)
    write(BIG_DIR, "text_checks", unique_texts)
    write(BIG_DIR, "appeal_address", addresses)
    write(BIG_DIR, "registry_address", registry)
    write(BIG_DIR, "territory_of", [[m] for m in _unique(df["municipality"].tolist())]
          + [[m, a] for m, a in _unique(zip(df["municipality"].tolist(), df["address"].tolist()))[:3000]])
    # начало текста обращения вместо адреса: функции адресов не должны расходиться и на произвольном тексте
    write(BIG_DIR, "address_noise", _unique(t.split("\n")[0][:120] for t in unique_texts)[:12000])

    # номера домов: из обращений против справочника, с перекосом в сторону близких номеров
    asked = _unique(h for h in (norm_house(split_appeal_address(a)[1]) for a in addresses) if h)
    known = _unique(h for h in (norm_house(split_registry_address(a)[3]) for a in registry) if h)
    ranges = [k for k in known if k[0] != k[1]]
    pairs = []
    for a in asked:
        near = [k for k in ranges if k[0] - 2 <= a[0] <= k[1] + 2]
        pairs += [[a, k] for k in rng.sample(near, min(4, len(near)))] + [[a, rng.choice(known)], [rng.choice(known), a], [a, a]]
    pairs += [[None, known[0]], [asked[0], None], [None, None]]
    write(BIG_DIR, "house_fits", pairs)

    # приоритет: все типы и запасной с настоящими темами, настоящие даты обращений, случайные сведения о доме
    cases = []
    codes = [t["code"] for t in T.types] + ["topic", "topic", None]
    for _ in range(6000):
        i = rng.randrange(len(texts))
        received = _d(dates[i])
        today = rng.choice([_d("2026-11-17"), received + timedelta(days=rng.choice(AGES)), received + timedelta(days=rng.randrange(0, 70)),
                            _d(rng.choice(TODAYS))])
        ctx = {}
        if rng.random() < 0.6:
            ctx["other_applicants"] = rng.choice([0, 1, 1, 2, 3, 4, 5, 7, 11, 12, 21, 22, 25, 101])
        if rng.random() < 0.5:
            ctx["repeat_applicant"] = rng.random() < 0.4
        if rng.random() < 0.5:
            ctx["prescription"] = rng.choice([None, {"same": rng.random() < 0.5, "deadline": (today + timedelta(days=rng.randrange(-40, 90))).isoformat()}])
        if rng.random() < 0.6:
            ctx["uk_rating"] = rng.choice([None, rng.randrange(0, 101), 40, 41])
        if rng.random() < 0.3:
            ctx["manual"] = rng.choice([0, 5, 10, -10, 20, -30])
        problem = {"problem": T.classify(texts[i], subs[i])} if rng.random() < 0.5 else {"describe": [rng.choice(codes), subs[i]]}
        cases.append(problem | {"appeal_date": received.isoformat(), "today": today.isoformat(), "ctx": ctx})
    write(BIG_DIR, "score", cases)

    cases = []
    for _ in range(800):
        i = rng.randrange(len(texts))
        apartment = extract_apartment(texts[i])
        cases.append({"problem": T.classify(texts[i], subs[i]), "address": df["address"].iloc[i],
                      "apartment": rng.choice([apartment, apartment, None, "", "12", "5а"]), "uk": rng.choice(uks + [None, {}]),
                      "today": (_d("2026-11-17") + timedelta(days=rng.randrange(-400, 60))).isoformat(),
                      "answer_days": rng.choice(ANSWER_DAYS), "about": rng.choice(ABOUTS)})
    write(BIG_DIR, "uk_request", cases)
    write(BIG_DIR, "info_letter", [{k: c[k] for k in ("problem", "address", "uk", "about")} for c in cases[:400]])
    cases = []
    for _ in range(600):
        i = rng.randrange(len(texts))
        day = _d("2026-11-17") + timedelta(days=rng.randrange(-30, 120))
        cases.append({"kind": rng.choice(["uk_letter_sent", "knm_planned", "prescription_active"]), "address": df["address"].iloc[i],
                      "uk_name": rng.choice(uks)["name"] or "" if rng.random() < 0.8 else "",
                      "knm_date": rng.choice([None, day.isoformat()]),
                      "prescription_deadline": rng.choice([None, (day + timedelta(days=17)).isoformat()])})
    write(BIG_DIR, "citizen_answer", cases)
    write(BIG_DIR, "add_workdays", [[(_d("2023-01-01") + timedelta(days=rng.randrange(0, 1800))).isoformat(), rng.randrange(-2, 40)]
                                     for _ in range(1000)])

    # маршрут: случайные точки по области и по городу, плюс настоящие координаты домов, если они посчитаны
    def point(city):
        box = (54.62, 54.80, 20.30, 20.65) if city else (54.3, 55.3, 19.6, 22.9)
        return [round(rng.uniform(box[0], box[1]), 6), round(rng.uniform(box[2], box[3]), 6)]

    coords_path = os.path.join(ROOT, "data", "derived", "house_coords.csv")
    real = []
    if os.path.exists(coords_path):
        with open(coords_path, encoding="utf-8", newline="") as f:
            real = [[round(float(r["lat"]), 7), round(float(r["lon"]), 7)] for r in csv.DictReader(f) if r["lat"] and r["lon"]]
    cases = []
    for k in range(600):
        n = rng.randrange(0, 13) if k % 10 else rng.randrange(13, 26)
        city = rng.random() < 0.7
        pts = [point(city) for _ in range(n)]
        if real and k % 3 == 0:
            pts = rng.sample(real, min(n, len(real)))
        if n > 2 and k % 7 == 0:
            pts[rng.randrange(n)] = pts[rng.randrange(n)]  # одна и та же точка дважды
        cases.append({"start": point(city), "pts": pts})
    write(BIG_DIR, "best_order", cases)
    write(BIG_DIR, "km_bits", [[point(k % 2), point(k % 3 == 0)] for k in range(6000)]
          + [[a, b] for a, b in zip(real, real[1:])])


if __name__ == "__main__":
    ap = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    ap.add_argument("--small", action="store_true", help="только выдуманный набор (коммитится)")
    ap.add_argument("--big", action="store_true", help="только набор на настоящих данных (data/derived/golden)")
    args = ap.parse_args()
    if args.small or not args.big:
        small()
        fuzz(SMALL_DIR, 250)
    if args.big or not args.small:
        fuzz(BIG_DIR, 40000)
        if os.path.exists(os.path.join(ROOT, "data", "raw", "appeals.parquet")):
            big()
        else:
            print("data/raw/appeals.parquet нет: большой набор только из случайных строк")
