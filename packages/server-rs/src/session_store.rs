use std::{path::Path, time::Duration};

use rusqlite::{params, types::Type, Connection, OpenFlags};
use serde_json::{json, Map, Value};

use crate::cursor::{self, Anchor, Filters};

fn optional_json(raw: Option<String>, column: usize) -> rusqlite::Result<Option<Value>> {
    raw.map(|value| {
        serde_json::from_str(&value).map_err(|error| {
            rusqlite::Error::FromSqlConversionFailure(column, Type::Text, Box::new(error))
        })
    })
    .transpose()
}

// Mirrors the TypeScript titlePattern: GLOB is case-sensitive, so each cased letter becomes a character class.
fn normalized_revert(raw: Option<String>) -> rusqlite::Result<Option<Value>> {
    let Some(raw) = raw else {
        return Ok(None);
    };
    let mut value: Value = serde_json::from_str(&raw).map_err(|error| {
        rusqlite::Error::FromSqlConversionFailure(16, Type::Text, Box::new(error))
    })?;
    let Some(object) = value.as_object_mut() else {
        return Err(rusqlite::Error::InvalidColumnType(
            16,
            "revert".into(),
            Type::Text,
        ));
    };

    // PersistedRevert converts the legacy path field to file and drops the legacy diff.
    object.remove("diff");
    if let Some(files) = object.get_mut("files").and_then(Value::as_array_mut) {
        for file in files {
            let Some(fields) = file.as_object_mut() else {
                return Err(rusqlite::Error::InvalidColumnType(
                    16,
                    "revert.files".into(),
                    Type::Text,
                ));
            };
            if let Some(path) = fields.remove("path") {
                fields.insert("file".into(), path);
            }
        }
    }
    Ok(Some(value))
}

fn title_pattern(search: &str) -> String {
    let mut pattern = String::from("*");
    for character in search.chars() {
        match character {
            '%' => pattern.push('*'),
            '_' => pattern.push('?'),
            value => {
                let lower = value.to_lowercase().collect::<Vec<_>>();
                let upper = value.to_uppercase().collect::<Vec<_>>();
                let mut forms = vec![value];
                if lower.len() == 1 && !forms.contains(&lower[0]) {
                    forms.push(lower[0]);
                }
                if upper.len() == 1 && !forms.contains(&upper[0]) {
                    forms.push(upper[0]);
                }
                if forms.len() > 1 {
                    pattern.push('[');
                    for form in forms {
                        pattern.push(form);
                    }
                    pattern.push(']');
                } else if "*?[".contains(value) {
                    pattern.push('[');
                    pattern.push(value);
                    pattern.push(']');
                } else {
                    pattern.push(value);
                }
            }
        }
    }
    pattern.push('*');
    pattern
}

fn put_optional(target: &mut Map<String, Value>, key: &str, value: Option<Value>) {
    if let Some(value) = value {
        target.insert(key.to_owned(), value);
    }
}

fn cursor_for(data: &[Value], filters: &Filters, direction: &str, first: bool) -> Option<String> {
    let item = if first { data.first()? } else { data.last()? };
    let id = item.get("id")?.as_str()?.to_owned();
    let time = item.get("time")?.get("updated")?.as_i64()?;
    cursor::encode(
        filters,
        Anchor {
            id,
            time,
            direction: direction.to_owned(),
        },
    )
}

pub fn list_sessions(
    database_path: &Path,
    filters: &Filters,
    anchor: Option<&Anchor>,
    limit: u32,
) -> rusqlite::Result<Value> {
    let connection = Connection::open_with_flags(
        database_path,
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )?;
    connection.busy_timeout(Duration::from_secs(2))?;

    let requested_order = filters.order.as_deref().unwrap_or("desc");
    let direction = anchor.map(|value| value.direction.as_str()).unwrap_or("next");
    let query_order = if direction == "previous" {
        if requested_order == "asc" { "desc" } else { "asc" }
    } else {
        requested_order
    };
    let order_sql = if query_order == "asc" { "ASC" } else { "DESC" };
    let archived_flag = filters
        .archived
        .as_deref()
        .map(|value| if value == "true" { 1_i64 } else { 0_i64 });
    let search_pattern = filters.search.as_deref().filter(|value| !value.is_empty()).map(title_pattern);
    let anchor_time = anchor.map(|value| value.time);
    let anchor_id = anchor.map(|value| value.id.as_str());

    let sql = format!(
        "SELECT
            id, project_id, workspace_id, parent_id, fork_session_id, fork_boundary,
            directory, path, title, metadata, cost,
            tokens_input, tokens_output, tokens_reasoning, tokens_cache_read, tokens_cache_write,
            revert, permission, agent, model,
            time_created, time_updated, time_busy, time_idle, time_viewed, idle_outcome, time_archived
         FROM session_v2
         WHERE (?1 IS NULL OR project_id = ?1)
           AND (?2 IS NULL OR directory = ?2)
           AND (?3 IS NULL OR (time_archived IS NOT NULL) = ?3)
           AND (?4 IS NULL OR title GLOB ?4)
           AND (?5 IS NULL OR (?5 = 'null' AND parent_id IS NULL) OR parent_id = ?5)
           AND (?6 IS NULL OR path = ?6 OR (?6 = '' AND path IS NULL AND directory = (SELECT worktree FROM project WHERE id = ?1)))
           AND (?7 IS NULL OR (?9 = 'asc' AND (time_updated > ?7 OR (time_updated = ?7 AND id > ?8)))
                            OR (?9 = 'desc' AND (time_updated < ?7 OR (time_updated = ?7 AND id < ?8))))
         ORDER BY time_updated {order_sql}, id {order_sql}
         LIMIT ?10"
    );

    let mut statement = connection.prepare(&sql)?;
    let rows = statement.query_map(
        params![
            filters.project.as_deref(),
            filters.directory.as_deref(),
            archived_flag,
            search_pattern,
            filters.parent_id.as_deref(),
            filters.subpath.as_deref(),
            anchor_time,
            anchor_id,
            query_order,
            i64::from(limit)
        ],
        |row| {
            let mut item = Map::new();
            item.insert("id".into(), json!(row.get::<_, String>(0)?));
            item.insert("projectID".into(), json!(row.get::<_, String>(1)?));

            let workspace_id: Option<String> = row.get(2)?;
            let parent_id: Option<String> = row.get(3)?;
            let fork_session_id: Option<String> = row.get(4)?;
            let fork_boundary = optional_json(row.get(5)?, 5)?;
            let directory: String = row.get(6)?;
            let subpath: Option<String> = row.get(7)?;
            let title: Option<String> = row.get(8)?;
            let stored_metadata = optional_json(row.get(9)?, 9)?;
            let cost: f64 = row.get(10)?;
            let input: i64 = row.get(11)?;
            let output: i64 = row.get(12)?;
            let reasoning: i64 = row.get(13)?;
            let cache_read: i64 = row.get(14)?;
            let cache_write: i64 = row.get(15)?;
            let revert = normalized_revert(row.get(16)?)?;
            let permissions = optional_json(row.get(17)?, 17)?;
            let agent: Option<String> = row.get(18)?;
            let model = optional_json(row.get(19)?, 19)?;
            let created: i64 = row.get(20)?;
            let updated: i64 = row.get(21)?;
            let busy: Option<i64> = row.get(22)?;
            let idle: Option<i64> = row.get(23)?;
            let viewed: Option<i64> = row.get(24)?;
            let outcome: Option<String> = row.get(25)?;
            let archived_at: Option<i64> = row.get(26)?;

            if let Some(value) = workspace_id {
                item.insert("location".into(), json!({"directory": directory, "workspaceID": value}));
            } else {
                item.insert("location".into(), json!({"directory": directory}));
            }
            if let Some(value) = parent_id {
                item.insert("parentID".into(), json!(value));
            }
            if let (Some(session_id), Some(boundary)) = (fork_session_id, fork_boundary) {
                item.insert("fork".into(), json!({"sessionID": session_id, "boundary": boundary}));
            }
            if let Some(metadata) = stored_metadata {
                match metadata {
                    Value::Object(mut values) => {
                        // Mirrors SessionCwdStore.readStored: this internal field is never public metadata.
                        values.remove("$opencode_experimental_cwd");
                        if !values.is_empty() {
                            item.insert("metadata".into(), Value::Object(values));
                        }
                    }
                    _ => {
                        return Err(rusqlite::Error::InvalidColumnType(
                            9,
                            "metadata".into(),
                            Type::Text,
                        ));
                    }
                }
            }
            if let Some(value) = subpath {
                item.insert("subpath".into(), json!(value));
            }
            if let Some(value) = title {
                item.insert("title".into(), json!(value));
            }
            if let Some(value) = agent {
                item.insert("agent".into(), json!(value));
            }
            put_optional(&mut item, "model", model);
            put_optional(&mut item, "permissions", permissions);
            put_optional(&mut item, "revert", revert);
            if let Some(value) = outcome {
                item.insert("outcome".into(), json!(value));
            }

            item.insert("cost".into(), json!(cost));
            item.insert(
                "tokens".into(),
                json!({
                    "input": input,
                    "output": output,
                    "reasoning": reasoning,
                    "cache": {"read": cache_read, "write": cache_write}
                }),
            );
            let mut time = Map::new();
            time.insert("created".into(), json!(created));
            time.insert("updated".into(), json!(updated));
            if let Some(value) = busy { time.insert("busy".into(), json!(value)); }
            if let Some(value) = idle { time.insert("idle".into(), json!(value)); }
            if let Some(value) = viewed { time.insert("viewed".into(), json!(value)); }
            if let Some(value) = archived_at { time.insert("archived".into(), json!(value)); }
            item.insert("time".into(), Value::Object(time));

            Ok(Value::Object(item))
        },
    )?;

    let mut data = rows.collect::<rusqlite::Result<Vec<_>>>()?;
    if direction == "previous" {
        data.reverse();
    }

    let mut cursor = Map::new();
    if let Some(value) = cursor_for(&data, filters, "previous", true) {
        cursor.insert("previous".into(), json!(value));
    }
    if let Some(value) = cursor_for(&data, filters, "next", false) {
        cursor.insert("next".into(), json!(value));
    }

    Ok(json!({"data": data, "cursor": cursor}))
}
