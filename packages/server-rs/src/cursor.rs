use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine as _};
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
pub struct Filters {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub order: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub search: Option<String>,
    #[serde(rename = "parentID", skip_serializing_if = "Option::is_none")]
    pub parent_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub archived: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub directory: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub project: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub subpath: Option<String>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct Anchor {
    pub id: String,
    pub time: i64,
    pub direction: String,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct Cursor {
    #[serde(flatten)]
    pub filters: Filters,
    pub anchor: Anchor,
}

pub fn decode(encoded: &str) -> Result<Cursor, &'static str> {
    let bytes = URL_SAFE_NO_PAD.decode(encoded).map_err(|_| "invalid base64 cursor")?;
    let cursor: Cursor = serde_json::from_slice(&bytes).map_err(|_| "invalid cursor payload")?;

    if cursor.anchor.direction != "previous" && cursor.anchor.direction != "next" {
        return Err("invalid cursor direction");
    }
    if cursor.filters.order.as_deref().is_some_and(|value| value != "asc" && value != "desc") {
        return Err("invalid cursor order");
    }
    if cursor.filters.archived.as_deref().is_some_and(|value| value != "true" && value != "false") {
        return Err("invalid cursor archive filter");
    }
    if cursor.filters.directory.is_some() && cursor.filters.project.is_some() {
        return Err("cursor cannot contain both directory and project");
    }
    if cursor.filters.subpath.is_some() && cursor.filters.project.is_none() {
        return Err("cursor subpath requires a project");
    }

    Ok(cursor)
}

pub fn encode(filters: &Filters, anchor: Anchor) -> Option<String> {
    let cursor = Cursor {
        filters: filters.clone(),
        anchor,
    };
    serde_json::to_vec(&cursor).ok().map(|bytes| URL_SAFE_NO_PAD.encode(bytes))
}
