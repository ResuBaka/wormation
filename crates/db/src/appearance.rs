use crate::{DbError, PgPool, Result, Uuid};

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
    pub light_custom_scheme_id: Option<Uuid>,
    pub dark_custom_scheme_id: Option<Uuid>,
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
        "light_custom_scheme_id, dark_custom_scheme_id, light_scheme, dark_scheme, corner_radius_px,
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
    light_id: Option<Uuid>,
    dark_id: Option<Uuid>,
) -> Result<i32> {
    let mut tx = pool.begin().await?;
    for (id, mode) in [(light_id, "light"), (dark_id, "dark")] {
        if let Some(id) = id
            && sqlx::query(
                "SELECT id FROM custom_color_schemes WHERE id=$1 AND mode=$2 FOR KEY SHARE",
            )
            .bind(id)
            .bind(mode)
            .fetch_optional(&mut *tx)
            .await?
            .is_none()
        {
            return Err(DbError::SchemeMode);
        }
    }
    // Older clients only send schemes. Preserve the radius atomically on update.
    let radius=sqlx::query_scalar(
        "INSERT INTO appearance_defaults (singleton, light_scheme, dark_scheme, corner_radius_px, light_custom_scheme_id, dark_custom_scheme_id)
         VALUES (TRUE, $1, $2, COALESCE($3, $4), $5, $6)
         ON CONFLICT (singleton) DO UPDATE
         SET light_custom_scheme_id=$5, dark_custom_scheme_id=$6, light_scheme = EXCLUDED.light_scheme, dark_scheme = EXCLUDED.dark_scheme,
             corner_radius_px = COALESCE($3, appearance_defaults.corner_radius_px)
         RETURNING corner_radius_px",
    )
    .bind(if light_id.is_some(){1}else{light})
    .bind(if dark_id.is_some(){1}else{dark})
    .bind(corner_radius_px)
    .bind(DEFAULT_CORNER_RADIUS_PX)
    .bind(light_id).bind(dark_id).fetch_one(&mut *tx).await?;
    tx.commit().await?;
    Ok(radius)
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

pub const MAX_CUSTOM_SCHEMES: usize = 50;
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, sqlx::Type)]
#[sqlx(type_name = "text", rename_all = "lowercase")]
#[serde(rename_all = "lowercase")]
pub enum ColorSchemeMode {
    Light,
    Dark,
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CustomSchemeTokens {
    pub background: String,
    pub foreground: String,
    pub card: String,
    pub muted: String,
    pub muted_foreground: String,
    pub border: String,
    pub control_border: String,
    pub primary: String,
    pub primary_foreground: String,
    pub secondary_accent: String,
    pub destructive: String,
    pub success: String,
    pub info: String,
    pub warning: String,
    pub literal: String,
    pub primary_text: Option<String>,
    pub ring: Option<String>,
    pub secondary: Option<String>,
    pub secondary_foreground: Option<String>,
    pub app_header: Option<String>,
}

impl CustomSchemeTokens {
    pub fn validate_and_normalize(mut self) -> Result<Self> {
        fn normalize(value: &mut str, field: &'static str) -> Result<()> {
            if value.len() != 7
                || !value.starts_with('#')
                || !value.as_bytes()[1..].iter().all(u8::is_ascii_hexdigit)
            {
                return Err(DbError::SchemeColor(field));
            }
            value.make_ascii_lowercase();
            Ok(())
        }
        normalize(&mut self.background, "background")?;
        normalize(&mut self.foreground, "foreground")?;
        normalize(&mut self.card, "card")?;
        normalize(&mut self.muted, "muted")?;
        normalize(&mut self.muted_foreground, "muted_foreground")?;
        normalize(&mut self.border, "border")?;
        normalize(&mut self.control_border, "control_border")?;
        normalize(&mut self.primary, "primary")?;
        normalize(&mut self.primary_foreground, "primary_foreground")?;
        normalize(&mut self.secondary_accent, "secondary_accent")?;
        normalize(&mut self.destructive, "destructive")?;
        normalize(&mut self.success, "success")?;
        normalize(&mut self.info, "info")?;
        normalize(&mut self.warning, "warning")?;
        normalize(&mut self.literal, "literal")?;
        if let Some(value) = &mut self.primary_text {
            normalize(value, "primary_text")?;
        }
        if let Some(value) = &mut self.ring {
            normalize(value, "ring")?;
        }
        if let Some(value) = &mut self.secondary {
            normalize(value, "secondary")?;
        }
        if let Some(value) = &mut self.secondary_foreground {
            normalize(value, "secondary_foreground")?;
        }
        if let Some(value) = &mut self.app_header {
            normalize(value, "app_header")?;
        }

        Ok(self)
    }
}

#[derive(Debug, sqlx::FromRow)]
pub struct CustomColorScheme {
    pub id: Uuid,
    pub name: String,
    pub mode: ColorSchemeMode,
    #[sqlx(json)]
    pub tokens: CustomSchemeTokens,
    pub created_at: chrono::DateTime<chrono::Utc>,
    pub updated_at: chrono::DateTime<chrono::Utc>,
}

fn scheme_error(error: sqlx::Error) -> DbError {
    if error.as_database_error().and_then(|e| e.constraint())
        == Some("custom_color_schemes_mode_lower_name_idx")
    {
        DbError::SchemeName
    } else {
        error.into()
    }
}

pub async fn list_custom_schemes(pool: &PgPool) -> Result<Vec<CustomColorScheme>> {
    Ok(
        sqlx::query_as("SELECT * FROM custom_color_schemes ORDER BY mode, lower(name), id")
            .fetch_all(pool)
            .await?,
    )
}

pub async fn create_custom_scheme(
    pool: &PgPool,
    name: &str,
    mode: ColorSchemeMode,
    tokens: CustomSchemeTokens,
) -> Result<CustomColorScheme> {
    let tokens = tokens.validate_and_normalize()?;
    let mut tx = pool.begin().await?;
    sqlx::query("SELECT pg_advisory_xact_lock(810181)")
        .execute(&mut *tx)
        .await?;
    if sqlx::query_scalar::<_, i64>("SELECT count(*) FROM custom_color_schemes")
        .fetch_one(&mut *tx)
        .await?
        >= MAX_CUSTOM_SCHEMES as i64
    {
        return Err(DbError::SchemeLimit);
    }
    let row = sqlx::query_as(
        "INSERT INTO custom_color_schemes(name,mode,tokens) VALUES ($1,$2,$3) RETURNING *",
    )
    .bind(name.trim())
    .bind(mode)
    .bind(sqlx::types::Json(tokens))
    .fetch_one(&mut *tx)
    .await
    .map_err(scheme_error)?;
    tx.commit().await?;
    Ok(row)
}

pub async fn update_custom_scheme(
    pool: &PgPool,
    id: Uuid,
    name: &str,
    tokens: CustomSchemeTokens,
) -> Result<Option<CustomColorScheme>> {
    sqlx::query_as(
        "UPDATE custom_color_schemes SET name=$2, tokens=$3, updated_at=now()
         WHERE id=$1 RETURNING *",
    )
    .bind(id)
    .bind(name.trim())
    .bind(sqlx::types::Json(tokens.validate_and_normalize()?))
    .fetch_optional(pool)
    .await
    .map_err(scheme_error)
}

pub async fn delete_custom_scheme(pool: &PgPool, id: Uuid) -> Result<Option<Defaults>> {
    let mut tx = pool.begin().await?;
    if sqlx::query("DELETE FROM custom_color_schemes WHERE id=$1")
        .bind(id)
        .execute(&mut *tx)
        .await?
        .rows_affected()
        == 0
    {
        return Ok(None);
    }
    let row = sqlx::query_as(concat!(
        "SELECT ",
        columns!(),
        " FROM appearance_defaults WHERE singleton"
    ))
    .fetch_optional(&mut *tx)
    .await?
    .unwrap_or_else(|| Defaults {
        corner_radius_px: DEFAULT_CORNER_RADIUS_PX,
        ..Defaults::default()
    });
    tx.commit().await?;
    Ok(Some(row))
}
