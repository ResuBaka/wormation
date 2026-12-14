use crate::{PgPool, Result};

#[derive(Debug, PartialEq)]
pub struct Logo {
    pub mime_type: String,
    pub data: Vec<u8>,
}

#[derive(Clone, Copy)]
pub enum LogoVariant {
    Light,
    Dark,
}

pub struct InstanceLogos {
    pub light: Option<Logo>,
    pub dark: Option<Logo>,
}

/// Installation-wide settings, shared by every tenant and server replica.
#[derive(Default, sqlx::FromRow)]
pub struct Defaults {
    pub light_scheme: i32,
    pub dark_scheme: i32,
    logo_mime_type: Option<String>,
    logo_data: Option<Vec<u8>>,
    dark_logo_mime_type: Option<String>,
    dark_logo_data: Option<Vec<u8>>,
}

impl Defaults {
    pub fn into_logos(self) -> InstanceLogos {
        let logo = |(mime_type, data)| Logo { mime_type, data };
        InstanceLogos {
            light: self.logo_mime_type.zip(self.logo_data).map(logo),
            dark: self.dark_logo_mime_type.zip(self.dark_logo_data).map(logo),
        }
    }
}

pub async fn defaults(pool: &PgPool) -> Result<Defaults> {
    Ok(sqlx::query_as(
        "SELECT light_scheme, dark_scheme, logo_mime_type, logo_data, dark_logo_mime_type, dark_logo_data
         FROM appearance_defaults WHERE singleton",
    )
    .fetch_optional(pool)
    .await?
    .unwrap_or_default())
}

pub async fn set_defaults(pool: &PgPool, light: i32, dark: i32) -> Result<()> {
    sqlx::query(
        "INSERT INTO appearance_defaults (singleton, light_scheme, dark_scheme)
         VALUES (TRUE, $1, $2)
         ON CONFLICT (singleton) DO UPDATE
         SET light_scheme = EXCLUDED.light_scheme, dark_scheme = EXCLUDED.dark_scheme",
    )
    .bind(light)
    .bind(dark)
    .execute(pool)
    .await?;
    Ok(())
}

pub async fn set_logo(
    pool: &PgPool,
    variant: LogoVariant,
    logo: Option<&Logo>,
) -> Result<InstanceLogos> {
    let sql = match variant {
        LogoVariant::Light => "INSERT INTO appearance_defaults (singleton, logo_mime_type, logo_data)
         VALUES (TRUE, $1, $2)
         ON CONFLICT (singleton) DO UPDATE
         SET logo_mime_type = EXCLUDED.logo_mime_type, logo_data = EXCLUDED.logo_data
         RETURNING light_scheme, dark_scheme, logo_mime_type, logo_data, dark_logo_mime_type, dark_logo_data",
        LogoVariant::Dark => "INSERT INTO appearance_defaults (singleton, dark_logo_mime_type, dark_logo_data)
         VALUES (TRUE, $1, $2)
         ON CONFLICT (singleton) DO UPDATE
         SET dark_logo_mime_type = EXCLUDED.dark_logo_mime_type, dark_logo_data = EXCLUDED.dark_logo_data
         RETURNING light_scheme, dark_scheme, logo_mime_type, logo_data, dark_logo_mime_type, dark_logo_data",
    };
    Ok(sqlx::query_as::<_, Defaults>(sql)
        .bind(logo.map(|logo| logo.mime_type.as_str()))
        .bind(logo.map(|logo| logo.data.as_slice()))
        .fetch_one(pool)
        .await?
        .into_logos())
}
