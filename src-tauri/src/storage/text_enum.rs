/// Énumération stockée en texte dans SQLite et transmise telle quelle à l'interface.
macro_rules! text_enum {
    ($(#[$meta:meta])* $name:ident { $($variant:ident = $text:tt),+ $(,)? }) => {
        $(#[$meta])*
        #[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize, ts_rs::TS)]
        #[ts(export)]
        pub enum $name { $( #[serde(rename = $text)] $variant ),+ }

        impl rusqlite::ToSql for $name {
            fn to_sql(&self, target: rusqlite::types::Assign) -> rusqlite::Result<()> {
                match self { $( Self::$variant => $text ),+ }.to_sql(target)
            }
        }

        impl rusqlite::types::FromSql for $name {
            fn column_result(
                value: rusqlite::types::ValueRef<'_>,
            ) -> rusqlite::types::FromSqlResult<Self> {
                match value.as_str()? {
                    $( $text => Ok(Self::$variant), )+
                    _ => Err(rusqlite::types::FromSqlError::InvalidType),
                }
            }
        }
    };
}
pub(super) use text_enum;
