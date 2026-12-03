//! Макрос для перечислений, которые в JSON пишутся строкой.

/// Объявляет перечисление, каждое значение которого в JSON — своя строка.
///
/// Кроме `Serialize` и `Deserialize` даёт список `ALL`, `as_str()` (строка из JSON), `Display` и разбор из строки.
/// С пометкой `label` добавляет `label()`: для перечислений, у которых строка из JSON и есть русская подпись.
macro_rules! wire_enum {
    (
        $(#[$meta:meta])*
        $vis:vis enum $name:ident {
            $( $(#[$vmeta:meta])* $variant:ident = $value:literal ),+ $(,)?
        }
    ) => {
        $(#[$meta])*
        #[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, ::serde::Serialize, ::serde::Deserialize)]
        $vis enum $name {
            $( $(#[$vmeta])* #[serde(rename = $value)] $variant, )+
        }

        impl $name {
            /// Все значения в порядке объявления.
            pub const ALL: &'static [$name] = &[$($name::$variant),+];

            /// Значение так, как оно пишется в JSON.
            pub const fn as_str(self) -> &'static str {
                match self {
                    $( $name::$variant => $value, )+
                }
            }
        }

        impl ::core::fmt::Display for $name {
            fn fmt(&self, f: &mut ::core::fmt::Formatter<'_>) -> ::core::fmt::Result {
                f.write_str(self.as_str())
            }
        }

        impl ::core::str::FromStr for $name {
            type Err = $crate::common::UnknownValue;

            fn from_str(s: &str) -> ::core::result::Result<Self, Self::Err> {
                match s {
                    $( $value => Ok($name::$variant), )+
                    _ => Err($crate::common::UnknownValue { what: stringify!($name), value: s.to_owned() }),
                }
            }
        }
    };
    (
        label;
        $(#[$meta:meta])*
        $vis:vis enum $name:ident { $($body:tt)+ }
    ) => {
        wire_enum! {
            $(#[$meta])*
            $vis enum $name { $($body)+ }
        }

        impl $name {
            /// Подпись по-русски: та же строка, что в JSON.
            pub const fn label(self) -> &'static str {
                self.as_str()
            }
        }
    };
}
