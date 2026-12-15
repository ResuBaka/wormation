use crate::{PgPool, Result};

const DEFAULT_CORNER_RADIUS_PX: i32 = 6;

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
    pub corner_radius_px: i32,
    logo_mime_type: Option<String>,
    logo_data: Option<Vec<u8>>,
    dark_logo_mime_type: Option<String>,
    dark_logo_data: Option<Vec<u8>>,
}

macro_rules! columns {
    () => {
        "light_scheme, dark_scheme, corner_radius_px,
         logo_mime_type, logo_data, dark_logo_mime_type, dark_logo_data"
    };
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
    Ok(sqlx::query_as(concat!(
        "SELECT ",
        columns!(),
        " FROM appearance_defaults WHERE singleton"
    ))
    .fetch_optional(pool)
    .await?
    .unwrap_or_else(|| Defaults {
        corner_radius_px: DEFAULT_CORNER_RADIUS_PX,
        ..Defaults::default()
    }))
}

pub async fn set_defaults(
    pool: &PgPool,
    light: i32,
    dark: i32,
    corner_radius_px: Option<i32>,
) -> Result<i32> {
    // Older clients only send schemes. Preserve the radius atomically on update.
    Ok(sqlx::query_scalar(
        "INSERT INTO appearance_defaults (singleton, light_scheme, dark_scheme, corner_radius_px)
         VALUES (TRUE, $1, $2, COALESCE($3, $4))
         ON CONFLICT (singleton) DO UPDATE
         SET light_scheme = EXCLUDED.light_scheme, dark_scheme = EXCLUDED.dark_scheme,
             corner_radius_px = COALESCE($3, appearance_defaults.corner_radius_px)
         RETURNING corner_radius_px",
    )
    .bind(light)
    .bind(dark)
    .bind(corner_radius_px)
    .bind(DEFAULT_CORNER_RADIUS_PX)
    .fetch_one(pool)
    .await?)
}

pub async fn set_logo(
    pool: &PgPool,
    variant: LogoVariant,
    logo: Option<&Logo>,
) -> Result<InstanceLogos> {
    let sql = match variant {
        LogoVariant::Light => concat!(
            "INSERT INTO appearance_defaults (singleton, logo_mime_type, logo_data)
             VALUES (TRUE, $1, $2)
             ON CONFLICT (singleton) DO UPDATE
             SET logo_mime_type = EXCLUDED.logo_mime_type, logo_data = EXCLUDED.logo_data
             RETURNING ",
            columns!()
        ),
        LogoVariant::Dark => concat!(
            "INSERT INTO appearance_defaults (singleton, dark_logo_mime_type, dark_logo_data)
             VALUES (TRUE, $1, $2)
             ON CONFLICT (singleton) DO UPDATE
             SET dark_logo_mime_type = EXCLUDED.dark_logo_mime_type, dark_logo_data = EXCLUDED.dark_logo_data
             RETURNING ",
            columns!()
        ),
    };
    Ok(sqlx::query_as::<_, Defaults>(sql)
        .bind(logo.map(|logo| logo.mime_type.as_str()))
        .bind(logo.map(|logo| logo.data.as_slice()))
        .fetch_one(pool)
        .await?
        .into_logos())
}
