//! Настройки: переменные окружения, затем файл `.env` в корне проекта (переменные окружения важнее).

use std::collections::HashMap;
use std::path::{Path, PathBuf};

pub const DEFAULT_DATABASE_URL: &str = "postgresql://kant@127.0.0.1:54329/inspector";
const DEFAULT_OLLAMA_URL: &str = "http://127.0.0.1:11434";
const DEFAULT_MODEL: &str = "gemma3:4b";

#[derive(Debug, Clone)]
pub struct Settings {
    /// Корень проекта: здесь лежат `.env`, `config/` и собранный интерфейс.
    pub root: PathBuf,
    values: HashMap<String, String>,
}

impl Settings {
    /// Читает окружение и `.env`. Корень — папка из `INSPECTOR_ROOT`, иначе ближайшая вверх от текущей,
    /// где есть `config/problem_types.json`, иначе текущая.
    pub fn load() -> Self {
        let root = find_root();
        let mut values = parse_env_file(&root.join(".env"));
        // окружение перекрывает файл, как `os.environ.setdefault` в Python
        values.extend(std::env::vars());
        Settings { root, values }
    }

    #[cfg(test)]
    pub fn from_pairs(pairs: &[(&str, &str)]) -> Self {
        Settings {
            root: PathBuf::from("."),
            values: pairs
                .iter()
                .map(|&(k, v)| (k.to_string(), v.to_string()))
                .collect(),
        }
    }

    /// Значение настройки; не задана — пустая строка.
    pub fn get(&self, name: &str) -> &str {
        self.values.get(name).map_or("", String::as_str)
    }

    fn get_or<'a>(&'a self, name: &str, default: &'a str) -> &'a str {
        self.values.get(name).map_or(default, String::as_str)
    }

    /// Число из настройки; не задано или не число — `None`.
    pub fn get_float(&self, name: &str) -> Option<f64> {
        let value: f64 = self.values.get(name)?.trim().parse().ok()?;
        value.is_finite().then_some(value)
    }

    pub fn database_url(&self) -> &str {
        self.get_or("DATABASE_URL", DEFAULT_DATABASE_URL)
    }

    pub fn ollama_url(&self) -> &str {
        self.get_or("OLLAMA_URL", DEFAULT_OLLAMA_URL)
    }

    pub fn llm_model(&self) -> &str {
        self.get_or("LLM_MODEL", DEFAULT_MODEL)
    }

    pub fn host(&self) -> &str {
        self.get_or("HOST", "127.0.0.1")
    }

    pub fn port(&self) -> Result<u16, String> {
        let raw = self.get_or("PORT", "8000");
        raw.trim()
            .parse()
            .map_err(|_| format!("PORT: «{raw}» — не номер порта"))
    }

    /// Папка с собранным интерфейсом; относительный путь считается от корня проекта.
    pub fn web_dist(&self) -> PathBuf {
        let dir = Path::new(self.get_or("WEB_DIST", "crates/web/dist"));
        if dir.is_absolute() {
            dir.to_path_buf()
        } else {
            self.root.join(dir)
        }
    }

    /// Ключ Яндекс Карт для интерфейса; пустой — ключа нет.
    pub fn yandex_key(&self) -> Option<String> {
        Some(self.get("YANDEX_MAPS_JS_KEY"))
            .filter(|key| !key.is_empty())
            .map(str::to_string)
    }

    /// Точка старта выездов из настроек.
    pub fn start(&self) -> (Option<f64>, Option<f64>) {
        (self.get_float("START_LAT"), self.get_float("START_LON"))
    }
}

fn find_root() -> PathBuf {
    if let Some(root) = std::env::var_os("INSPECTOR_ROOT").filter(|p| !p.is_empty()) {
        return PathBuf::from(root);
    }
    let cwd = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
    cwd.ancestors()
        .find(|dir| dir.join("config").join("problem_types.json").is_file())
        .unwrap_or(&cwd)
        .to_path_buf()
}

/// Строки `КЛЮЧ=значение`; пустые строки и строки с `#` в начале пропускаются, кавычки вокруг значения снимаются.
fn parse_env_file(path: &Path) -> HashMap<String, String> {
    let Ok(text) = std::fs::read_to_string(path) else {
        return HashMap::new();
    };
    parse_env(&text)
}

fn parse_env(text: &str) -> HashMap<String, String> {
    let mut values = HashMap::new();
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if let Some((key, value)) = line.split_once('=') {
            let value = value.trim().trim_matches('"').trim_matches('\'');
            // при повторе ключа действует первая строка, как в Python
            values
                .entry(key.trim().to_string())
                .or_insert_with(|| value.to_string());
        }
    }
    values
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn env_file_lines() {
        let values = parse_env(
            "# комментарий\n\nDATABASE_URL = postgresql://u@h/db\nKEY=\"a=b\"\nEMPTY=\nKEY=второй\nбез знака равно\nQ='x'\n",
        );
        assert_eq!(values["DATABASE_URL"], "postgresql://u@h/db");
        assert_eq!(values["KEY"], "a=b");
        assert_eq!(values["EMPTY"], "");
        assert_eq!(values["Q"], "x");
        assert_eq!(values.len(), 4);
    }

    #[test]
    fn defaults_and_numbers() {
        let s = Settings::from_pairs(&[
            ("START_LAT", " 54.71 "),
            ("START_LON", "восток"),
            ("PORT", "8001"),
        ]);
        assert_eq!(s.start(), (Some(54.71), None));
        assert_eq!(s.port(), Ok(8001));
        assert_eq!(s.database_url(), DEFAULT_DATABASE_URL);
        assert_eq!(s.yandex_key(), None);
        assert_eq!(s.host(), "127.0.0.1");
        assert!(Settings::from_pairs(&[("PORT", "x")]).port().is_err());
    }
}
