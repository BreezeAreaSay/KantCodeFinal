//! Где лежит проект и как подключиться к базе: окружение, затем файл `.env` в корне, как в `core/settings.py`.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, anyhow};
use postgres::config::Host;
use postgres::{Client, Config, NoTls};

pub const DEFAULT_DATABASE_URL: &str = "postgresql://kant@127.0.0.1:54329/inspector";

pub struct Settings {
    /// Корень проекта: от него считаются `db/schema.sql`, `config/` и `data/`.
    pub root: PathBuf,
    env_file: HashMap<String, String>,
}

impl Settings {
    pub fn load() -> Result<Self> {
        let root = find_root()?;
        let env_file = read_env_file(&root.join(".env"))?;
        Ok(Settings { root, env_file })
    }

    /// Значение настройки: переменная окружения важнее файла. Пустое значение — как будто не задано.
    pub fn get(&self, name: &str) -> Option<String> {
        std::env::var(name)
            .ok()
            .filter(|v| !v.trim().is_empty())
            .or_else(|| self.env_file.get(name).cloned())
            .filter(|v| !v.trim().is_empty())
    }

    pub fn path(&self, relative: &str) -> PathBuf {
        self.root.join(relative)
    }

    fn database_config(&self) -> Result<Config> {
        self.get("DATABASE_URL")
            .unwrap_or_else(|| DEFAULT_DATABASE_URL.to_string())
            .parse()
            .context("адрес базы в DATABASE_URL не разобран")
    }

    /// Подключение без TLS. Вторым значением — база словами, без пароля: «inspector на 127.0.0.1:54329».
    pub fn connect(&self) -> Result<(Client, String)> {
        let config = self.database_config()?;
        let name = describe(&config);
        let client = config
            .connect(NoTls)
            .with_context(|| format!("не удалось подключиться к базе {name}"))?;
        Ok((client, name))
    }
}

fn describe(config: &Config) -> String {
    let host = match config.get_hosts().first() {
        Some(Host::Tcp(host)) => host.clone(),
        Some(Host::Unix(path)) => path.display().to_string(),
        None => "localhost".into(),
    };
    let port = config.get_ports().first().copied().unwrap_or(5432);
    let db = config.get_dbname().or(config.get_user()).unwrap_or("?");
    format!("{db} на {host}:{port}")
}

/// Корень проекта — папка с `db/schema.sql`: текущая или выше неё, иначе та, откуда программу собирали.
fn find_root() -> Result<PathBuf> {
    let marker = Path::new("db").join("schema.sql");
    let cwd = std::env::current_dir().context("не удалось узнать текущую папку")?;
    cwd.ancestors()
        .chain(Path::new(env!("CARGO_MANIFEST_DIR")).ancestors())
        .find(|dir| dir.join(&marker).is_file())
        .map(Path::to_path_buf)
        .ok_or_else(|| {
            anyhow!("не найден корень проекта (папка с db/schema.sql): запустите программу из папки проекта")
        })
}

/// Строки `КЛЮЧ=значение`; пустые строки и строки с «#» в начале пропускаются, кавычки вокруг значения снимаются.
fn read_env_file(path: &Path) -> Result<HashMap<String, String>> {
    if !path.exists() {
        return Ok(HashMap::new());
    }
    let text = std::fs::read_to_string(path)
        .with_context(|| format!("не удалось прочитать {}", path.display()))?;
    Ok(parse_env(&text))
}

fn parse_env(text: &str) -> HashMap<String, String> {
    let mut out = HashMap::new();
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if let Some((key, value)) = line.split_once('=') {
            let value = value.trim().trim_matches('"').trim_matches('\'');
            // os.environ.setdefault: из повторов действует первый
            out.entry(key.trim().to_string())
                .or_insert_with(|| value.to_string());
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn env_file_like_python() {
        let env = parse_env(
            "# База\nDATABASE_URL=postgresql://u@h:1/db?a=b\n\nKEY = \"в кавычках\" \nEMPTY=\nбез знака равно\nQ='x'\n",
        );
        assert_eq!(env["DATABASE_URL"], "postgresql://u@h:1/db?a=b");
        assert_eq!(env["KEY"], "в кавычках");
        assert_eq!(env["EMPTY"], "");
        assert_eq!(env["Q"], "x");
        assert_eq!(env.len(), 4);
    }

    #[test]
    fn database_is_named_without_password() {
        let config: Config = "postgresql://kant:secret@127.0.0.1:54329/inspector"
            .parse()
            .unwrap();
        assert_eq!(describe(&config), "inspector на 127.0.0.1:54329");
    }
}
