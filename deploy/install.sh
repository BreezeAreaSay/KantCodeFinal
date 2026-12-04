#!/usr/bin/env bash
# Установка и обновление на сервере Ubuntu или Debian одной командой. Запускать из папки проекта:
#
#   sudo deploy/install.sh                                   # сайт на http://адрес-сервера:8000
#   sudo deploy/install.sh --domain hackathon.iampiligrim.space   # сайт на домене за nginx, с HTTPS
#   sudo deploy/install.sh --reload                          # то же и база заново из выгрузки
#
# Перед первым запуском положите выгрузку организаторов в data/raw/ (appeals.parquet и «Жилищный надзор 2026.xlsx»)
# и, если есть, ключи Яндекса в .env (образец — .env.example; остальное скрипт заполнит сам).
#
# Что делает: ставит PostgreSQL и компилятор, заводит пользователя inspector, базу и пароль к ней, ставит Rust и trunk,
# собирает сервер, загрузчик и интерфейс, загружает базу (если она пустая или задан --reload), ставит службу systemd
# и, если задан --domain, nginx и сертификат HTTPS от Let's Encrypt (домен уже должен указывать на этот сервер).
# Повторный запуск обновляет: пересобирает и перезапускает, данные и HTTPS не трогает. Округа за инспекторами при первом
# запуске нового сервера закрепляет он сам; обращения заново по округам раздаёт `bin/inspector rebalance` (см. README).
# После загрузки данных (первый раз или --reload) скрипт делает это сам.
set -euo pipefail

DOMAIN=""
RELOAD=0
while [ $# -gt 0 ]; do
  case "$1" in
    --domain) DOMAIN="${2:?после --domain нужен домен}"; shift 2 ;;
    --reload) RELOAD=1; shift ;;
    -h|--help) sed -n '2,16p' "$0"; exit 0 ;;
    *) echo "Неизвестный параметр: $1 (см. --help)" >&2; exit 2 ;;
  esac
done

[ "$(id -u)" -eq 0 ] || { echo "Запустите через sudo: sudo $0 $*" >&2; exit 1; }
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
APP_USER=inspector
DB_NAME=inspector
TRUNK_VERSION=0.22.2
cd "$ROOT"
step() { printf '\n== %s\n' "$*"; }
as_app() { sudo -u "$APP_USER" -H bash -lc "cd '$ROOT' && $*"; }

# заменить строку КЛЮЧ=… в .env или дописать её
set_env() {
  if grep -q "^$1=" .env; then sed -i "s|^$1=.*|$1=$2|" .env; else printf '%s=%s\n' "$1" "$2" >> .env; fi
}
env_value() { grep -m1 "^$1=" .env 2>/dev/null | cut -d= -f2- || true; }

step "Пакеты"
export DEBIAN_FRONTEND=noninteractive
apt-get update -qq
apt-get install -y -qq build-essential pkg-config curl ca-certificates git postgresql >/dev/null
[ -n "$DOMAIN" ] && apt-get install -y -qq nginx >/dev/null
systemctl enable --now postgresql >/dev/null

step "Пользователь $APP_USER"
id "$APP_USER" >/dev/null 2>&1 || useradd --create-home --shell /bin/bash "$APP_USER"
chown -R "$APP_USER": "$ROOT"
sudo -u "$APP_USER" test -r "$ROOT/Cargo.toml" \
  || { echo "Пользователю $APP_USER не видна папка $ROOT: склонируйте проект в /opt/inspector и запустите оттуда." >&2; exit 1; }

step "Настройки .env"
NEW_ENV=0
[ -f .env ] || { cp .env.example .env; NEW_ENV=1; }
if [ -z "$(env_value DATABASE_URL)" ] || [[ "$(env_value DATABASE_URL)" == *54329* ]]; then
  PASS="$(head -c 18 /dev/urandom | od -An -tx1 | tr -d ' \n')"
  set_env DATABASE_URL "postgresql://$APP_USER:$PASS@127.0.0.1:5432/$DB_NAME"
fi
if [ -n "$DOMAIN" ]; then set_env HOST 127.0.0.1; else set_env HOST 0.0.0.0; fi
[ -n "$(env_value PORT)" ] || set_env PORT 8000
set_env WEB_DIST crates/web/dist
# Вход: стенд показа работает с тестовыми аккаунтами. Без AUTH_DEMO=1 их нет и войти нельзя.
# Явно заданный в старом .env AUTH_DEMO не трогаем.
if [ "$NEW_ENV" = 1 ] || [ -z "$(env_value AUTH_DEMO)" ]; then set_env AUTH_DEMO 1; fi
# Без домена сайт открывается по http: cookie входа без флага Secure, иначе браузер её не сохранит.
if [ -n "$DOMAIN" ]; then set_env AUTH_LOCAL_HTTP 0; else set_env AUTH_LOCAL_HTTP 1; fi
chown "$APP_USER": .env && chmod 600 .env

step "База PostgreSQL"
PASS="$(env_value DATABASE_URL | sed -n 's|^postgresql://[^:]*:\([^@]*\)@.*|\1|p')"
if sudo -u postgres psql -tAc "select 1 from pg_roles where rolname = '$APP_USER'" | grep -q 1; then
  sudo -u postgres psql -qc "alter role $APP_USER login password '$PASS'"
else
  sudo -u postgres psql -qc "create role $APP_USER login password '$PASS'"
fi
sudo -u postgres psql -tAc "select 1 from pg_database where datname = '$DB_NAME'" | grep -q 1 \
  || sudo -u postgres createdb -O "$APP_USER" "$DB_NAME"

step "Rust и trunk"
as_app 'command -v cargo >/dev/null || curl --proto "=https" --tlsv1.2 -sSf https://sh.rustup.rs | sh -s -- -y -q --profile minimal'
as_app 'source ~/.cargo/env && rustup target add wasm32-unknown-unknown >/dev/null'
as_app "source ~/.cargo/env && (trunk --version 2>/dev/null | grep -q $TRUNK_VERSION || curl -sSL https://github.com/trunk-rs/trunk/releases/download/v$TRUNK_VERSION/trunk-x86_64-unknown-linux-gnu.tar.gz | tar -xz -C ~/.cargo/bin)"

step "Сборка (первый раз 10–20 минут)"
# на маленьком сервере сборка в много потоков съедает память: меньше 6 ГБ — два потока
MEM_GB=$(( $(awk '/MemTotal/ {print $2}' /proc/meminfo) / 1024 / 1024 ))
JOBS=$(nproc); [ "$MEM_GB" -lt 6 ] && JOBS=2
FREE_GB=$(( $(df --output=avail -k "$ROOT" | tail -1) / 1024 / 1024 ))
[ "$FREE_GB" -lt 3 ] && echo "Внимание: на диске свободно ${FREE_GB} ГБ, сборке нужно около 2,5 ГБ."
as_app "source ~/.cargo/env && CARGO_BUILD_JOBS=$JOBS deploy/build.sh"

step "Данные"
FILLED="$(as_app "psql '$(env_value DATABASE_URL)' -tAc 'select count(*) from appeals' 2>/dev/null" || true)"
if [ "$RELOAD" -eq 1 ] || [ -z "$FILLED" ] || [ "$FILLED" = "0" ]; then
  for f in "data/raw/appeals.parquet" "data/raw/Жилищный надзор 2026.xlsx"; do
    [ -f "$f" ] || { echo "Нет файла $f: положите выгрузку организаторов в data/raw/ и запустите скрипт ещё раз." >&2; exit 1; }
  done
  systemctl stop inspector 2>/dev/null || true
  as_app 'bin/inspector-loader load'
  as_app 'bin/inspector-loader geocode' || echo "Координаты дозапросить не удалось (нет сети?) — карта покажет только дома из справочника."
  # загрузчик раздаёт обращения по кругу: закрепляем округа за инспекторами и раздаём заново по округам (с записью в журнал)
  as_app 'bin/inspector rebalance'
  # новые обращения — у администратора: считаем состояние и расставляем этапы (у кого уже были действия, остаётся у инспектора)
  as_app 'bin/inspector recompute'
  as_app 'bin/inspector stages --force'
else
  echo "В базе уже $FILLED обращений — не трогаю (заново: --reload)."
fi

step "Служба inspector"
sed -e "s|@ROOT@|$ROOT|g" -e "s|@USER@|$APP_USER|g" deploy/inspector.service > /etc/systemd/system/inspector.service
systemctl daemon-reload
systemctl enable inspector >/dev/null
systemctl restart inspector

CERT="/etc/letsencrypt/live/$DOMAIN/fullchain.pem"
if [ -n "$DOMAIN" ]; then
  step "nginx для $DOMAIN"
  SITE=/etc/nginx/sites-available/inspector
  # certbot дописывает в эту настройку HTTPS: при обновлении её не перезаписываем, иначе HTTPS пропадёт
  if [ -f "$CERT" ] && grep -q "managed by Certbot" "$SITE" 2>/dev/null; then
    echo "Настройка nginx с HTTPS уже есть — не трогаю."
  else
    sed "s|@DOMAIN@|$DOMAIN|g" deploy/nginx.conf > "$SITE"
  fi
  ln -sf "$SITE" /etc/nginx/sites-enabled/inspector
  nginx -t -q && systemctl reload nginx
  URL="http://$DOMAIN"
else
  URL="http://$(hostname -I | awk '{print $1}'):$(env_value PORT)"
fi

step "Проверка"
for _ in $(seq 1 30); do curl -sf -o /dev/null "http://127.0.0.1:$(env_value PORT)/api/meta" && break; sleep 1; done
curl -sf -o /dev/null "http://127.0.0.1:$(env_value PORT)/api/meta" \
  || { echo "Сервер не ответил. Журнал: journalctl -u inspector -n 50" >&2; exit 1; }

if [ -n "$DOMAIN" ]; then
  if [ -f "$CERT" ] && grep -q "managed by Certbot" "$SITE"; then
    URL="https://$DOMAIN"
  elif ss -ltnp | grep ':443 ' | grep -v nginx >/dev/null; then
    echo "Порт 443 занят другой программой, поэтому HTTPS здесь не ставлю: сайт работает по http."
  else
    step "HTTPS для $DOMAIN"
    apt-get install -y -qq certbot python3-certbot-nginx >/dev/null
    # без вопросов: согласие с условиями Let's Encrypt, без почты; продлевать сертификат будет certbot.timer
    if certbot --nginx -d "$DOMAIN" --redirect --agree-tos --register-unsafely-without-email -n; then
      URL="https://$DOMAIN"
    else
      echo "Сертификат получить не удалось. Проверьте, что $DOMAIN указывает на этот сервер (getent hosts $DOMAIN)"
      echo "и что порты 80 и 443 открыты, и запустите скрипт ещё раз. Пока сайт работает по http."
    fi
  fi
fi
echo "Готово: $URL"
