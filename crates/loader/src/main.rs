//! Загрузка данных в базу помощника инспектора: то, что раньше делали три скрипта Python.
//!
//! - `load` — привязка домов из обращений к справочнику (`scripts/match_houses.py`) и загрузка базы
//!   (`scripts/load_db.py`), после неё к базе применяется кэш координат;
//! - `geocode` — координаты домов с выездами (`scripts/geocode_houses.py`).
//!
//! Результат `load` сверен с Python строка в строку: `tools/dev/compare-db.sh`.

use std::path::PathBuf;
use std::process::ExitCode;

use anyhow::{Result, anyhow, bail};

mod files;
mod geocode;
mod load;
mod matching;
mod py;
mod sheet;
mod settings;
// Приватный модуль пакета domain подключён как есть: загрузчику нужны те же правила «как в Python»
// (пробелы, `\w`, `\b`), по которым сверены перенесённые функции, а наружу domain их не отдаёт.
#[allow(dead_code)]
#[path = "../../domain/src/pycompat.rs"]
mod pycompat;

use settings::Settings;

const USAGE: &str = "\
Загрузка данных в базу помощника инспектора.

  inspector-loader load [--appeals ФАЙЛ] [--registry ФАЙЛ] [--today ГГГГ-ММ-ДД] [--keep-matches ФАЙЛ]
      Пересоздаёт все таблицы и загружает обращения, дома, организации, дела и демо-предписания.
      --appeals       выгрузка обращений, по умолчанию data/raw/appeals.parquet
      --registry      реестр дел, по умолчанию «data/raw/Жилищный надзор 2026.xlsx»
      --today         «сегодня» прототипа, по умолчанию 2026-11-17 — последний день в датасете
      --keep-matches  дополнительно записать таблицу привязки домов в CSV, например data/derived/appeal_houses.csv
      Очередь обращений не считается: её заполнит сервер при запуске.

  inspector-loader geocode [--all-open] [--retry]
      Находит координаты домов с действующими предписаниями и назначенными проверками.
      --all-open      плюс дома всех открытых обращений
      --retry         заново спросить о домах, которые раньше не нашлись

Адрес базы — DATABASE_URL из окружения или из файла .env в корне проекта.
";

const DEFAULT_TODAY: &str = "2026-11-17";

/// Разобранные ключи команды: с значением (`--today 2026-11-17`, `--today=2026-11-17`) и без (`--retry`).
struct Flags {
    values: Vec<(String, String)>,
    switches: Vec<String>,
}

impl Flags {
    fn parse(args: &[String], with_value: &[&str], switches: &[&str]) -> Result<Flags> {
        let mut flags = Flags {
            values: Vec::new(),
            switches: Vec::new(),
        };
        let mut args = args.iter();
        while let Some(arg) = args.next() {
            let (name, inline) = match arg.split_once('=') {
                Some((name, value)) => (name, Some(value)),
                None => (arg.as_str(), None),
            };
            if switches.contains(&name) && inline.is_none() {
                flags.switches.push(name.to_string());
            } else if with_value.contains(&name) {
                let value = match inline {
                    Some(value) => value.to_string(),
                    None => args
                        .next()
                        .ok_or_else(|| anyhow!("после {name} нужно значение"))?
                        .clone(),
                };
                flags.values.push((name.to_string(), value));
            } else {
                bail!("непонятный ключ: {arg}");
            }
        }
        Ok(flags)
    }

    fn value(&self, name: &str) -> Option<&str> {
        self.values
            .iter()
            .rev()
            .find(|(n, _)| n == name)
            .map(|(_, v)| v.as_str())
    }

    fn switch(&self, name: &str) -> bool {
        self.switches.iter().any(|s| s == name)
    }
}

enum Command {
    Load(load::Args),
    Geocode(geocode::Args),
}

/// Команда из аргументов; ошибка здесь — это ошибка вызова, после неё печатается справка.
fn parse(args: &[String]) -> Result<Command> {
    let Some((command, rest)) = args.split_first() else {
        bail!("не указана команда");
    };
    match command.as_str() {
        "load" => {
            let flags = Flags::parse(
                rest,
                &["--appeals", "--registry", "--today", "--keep-matches"],
                &[],
            )?;
            let today = flags.value("--today").unwrap_or(DEFAULT_TODAY);
            Ok(Command::Load(load::Args {
                appeals: flags.value("--appeals").map(PathBuf::from),
                registry: flags.value("--registry").map(PathBuf::from),
                today: files::iso_date(today)
                    .ok_or_else(|| anyhow!("--today: «{today}» не дата вида ГГГГ-ММ-ДД"))?,
                keep_matches: flags.value("--keep-matches").map(PathBuf::from),
            }))
        }
        "geocode" => {
            let flags = Flags::parse(rest, &[], &["--all-open", "--retry"])?;
            Ok(Command::Geocode(geocode::Args {
                all_open: flags.switch("--all-open"),
                retry: flags.switch("--retry"),
            }))
        }
        other => bail!("непонятная команда: {other}"),
    }
}

fn run(command: &Command) -> Result<()> {
    let settings = Settings::load()?;
    match command {
        Command::Load(args) => load::run(&settings, args),
        Command::Geocode(args) => geocode::run(&settings, args),
    }
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.iter().any(|a| a == "--help" || a == "-h") {
        print!("{USAGE}");
        return ExitCode::SUCCESS;
    }
    let command = match parse(&args) {
        Ok(command) => command,
        Err(e) => {
            eprintln!("Ошибка: {e:#}\n\n{USAGE}");
            return ExitCode::from(2);
        }
    };
    match run(&command) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("Ошибка: {e:#}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn flags() {
        let args: Vec<String> = ["--today=2026-01-02", "--appeals", "a b.parquet", "--retry"]
            .map(String::from)
            .to_vec();
        let flags =
            Flags::parse(&args, &["--today", "--appeals"], &["--retry", "--all-open"]).unwrap();
        assert_eq!(flags.value("--today"), Some("2026-01-02"));
        assert_eq!(flags.value("--appeals"), Some("a b.parquet"));
        assert!(flags.switch("--retry") && !flags.switch("--all-open"));
        assert!(Flags::parse(&args, &["--today"], &["--retry"]).is_err());
        assert!(Flags::parse(&["--today".to_string()], &["--today"], &[]).is_err());
    }
}
