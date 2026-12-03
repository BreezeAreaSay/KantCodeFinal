#!/usr/bin/env bash
# Сверяет две базы помощника инспектора таблица за таблицей: число строк и всё содержимое.
# Нужен, чтобы проверить, что загрузка на Rust (inspector-loader load) даёт то же, что scripts/load_db.py.
#
#   tools/dev/compare-db.sh [база-эталон] [проверяемая база] [--coords]
#
# По умолчанию: inspector_load_py и inspector_load_rs. Сервер базы — из PGHOST, PGPORT, PGUSER
# (по умолчанию 127.0.0.1:54329, пользователь kant).
#
# Каждая таблица выгружается в текст, отсортированный по первому столбцу (это её ключ), и сравнивается diff.
# Координаты домов (lat, lon) сравниваются только с ключом --coords: Python ставит их отдельным скриптом
# geocode_houses.py, а inspector-loader — сразу при загрузке, из кэша.
# Таблица appeal_state не сравнивается: её считает не загрузчик, а сервер при запуске.
#
# Код возврата 0 — расхождений нет. Выгрузки и различия остаются в папке, которую скрипт назовёт в конце.
set -euo pipefail

export PGHOST="${PGHOST:-127.0.0.1}" PGPORT="${PGPORT:-54329}" PGUSER="${PGUSER:-kant}"
coords=0
dbs=()
for arg in "$@"; do
    case "$arg" in
        --coords) coords=1 ;;
        -h|--help) sed -n '2,15p' "$0" | sed 's/^# \{0,1\}//'; exit 0 ;;
        *) dbs+=("$arg") ;;
    esac
done
ref="${dbs[0]:-inspector_load_py}"
new="${dbs[1]:-inspector_load_rs}"
out="$(mktemp -d "${TMPDIR:-/tmp}/compare-db.XXXXXX")"

tables=(meta companies houses house_management inspectors appeals cases prescriptions)

# Столбцы таблицы через запятую в порядке схемы; у домов без ключа --coords — без координат.
columns() {
    local skip="''"
    if [[ "$2" == houses && $coords == 0 ]]; then skip="'lat', 'lon'"; fi
    psql -d "$1" -XAtc "select string_agg(quote_ident(column_name), ', ' order by ordinal_position)
                        from information_schema.columns
                        where table_schema = 'public' and table_name = '$2' and column_name not in ($skip)"
}

dump() {
    local cols
    cols="$(columns "$1" "$2")"
    if [[ -z "$cols" ]]; then echo "в базе $1 нет таблицы $2" >&2; return 1; fi
    echo "$cols"
    psql -d "$1" -XAtc "copy (select $cols from $2 order by 1) to stdout"
}

# Счётчики номеров: от них зависит, какой номер получит следующая строка.
sequences() {
    local table
    for table in houses house_management appeals cases; do
        psql -d "$1" -XAtc "select '$table', last_value, is_called from ${table}_id_seq"
    done
}

failed=0
printf '%-18s %10s %10s  %s\n' "таблица" "$ref" "$new" "расхождения"
for t in "${tables[@]}" sequences; do
    if [[ $t == sequences ]]; then
        sequences "$ref" > "$out/$t.ref.txt"
        sequences "$new" > "$out/$t.new.txt"
    else
        dump "$ref" "$t" > "$out/$t.ref.txt"
        dump "$new" "$t" > "$out/$t.new.txt"
    fi
    # первая строка выгрузки таблицы — список столбцов, строк данных на одну меньше
    header=$([[ $t == sequences ]] && echo 0 || echo 1)
    n_ref=$(($(wc -l < "$out/$t.ref.txt") - header))
    n_new=$(($(wc -l < "$out/$t.new.txt") - header))
    if diff "$out/$t.ref.txt" "$out/$t.new.txt" > "$out/$t.diff"; then
        verdict="нет"
        rm "$out/$t.diff"
    else
        verdict="есть: $(grep -c '^[<>]' "$out/$t.diff") строк, см. $out/$t.diff"
        failed=1
    fi
    printf '%-18s %10s %10s  %s\n' "$t" "$n_ref" "$n_new" "$verdict"
done

for db in "$ref" "$new"; do
    echo "appeal_state в $db: $(psql -d "$db" -XAtc 'select count(*) from appeal_state') строк (не сравнивается)"
done
if [[ $failed == 0 ]]; then
    echo "Расхождений нет. Выгрузки: $out"
else
    echo "Есть расхождения. Выгрузки и различия: $out"
fi
exit $failed
