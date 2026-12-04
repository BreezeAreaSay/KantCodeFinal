//! Учётная запись приложения и вход.
use serde::{Deserialize, Serialize};

wire_enum! {
    /// Роль учётной записи.
    pub enum Role {
        /// Инспектор.
        Inspector = "inspector",
        /// Администратор отдела. Внутренний код роли — `manager`, в интерфейсе она называется «администратор».
        Manager = "manager",
    }
}

/// Профиль текущего пользователя.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Account {
    /// Логин.
    pub login: String,
    /// Имя для отображения.
    pub name: String,
    /// Роль.
    pub role: Role,
    /// Связь со справочником инспекторов.
    pub inspector_id: Option<i32>,
}

/// Вход по паролю.
#[derive(Serialize, Deserialize)]
pub struct LoginBody {
    /// Логин.
    pub login: String,
    /// Пароль.
    pub password: String,
}

/// Состояние входа и каталог аккаунтов на демонстрационном стенде.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Session {
    /// Профиль после входа.
    pub account: Option<Account>,
    /// Учётные записи, доступные в демонстрационном режиме.
    pub demo_accounts: Vec<Account>,
    /// Общий пароль демонстрационного стенда.
    pub demo_password: Option<String>,
    /// Подключён ли шлюз ЕСИА.
    pub esia: bool,
}
