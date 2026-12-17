use std::{path::Path, time::Duration};

use rusqlite::{params, types::Type, Connection, OpenFlags};
use serde_json::{json, Map, Value};

fn optional_json(raw: Option<String>, column: usize) -> rusqlite::Result<Option<Value>> {
    raw.map(|value| {
        serde_json::from_str(&value).map_err(|error| {
            rusqlite::Error::FromSqlConversionFailure(column, Type::Text, Box::new(error))
        })
    })
    .transpose()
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

pub fn list_sessions(
    database_path: &Path,
    project: Option<&str>,
    directory: Option<&str>,
    archived: Option<bool>,
    search: Option<&str>,
    parent_id: Option<&str>,
    subpath: Option<&str>,
    limit: u32,
    order: &str,
) -> rusqlite::Result<Value> {
    let connection = Connection::open_with_flags(
        database_path,
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )?;
    connection.busy_timeout(Duration::from_secs(2))?;

    let order_sql = if order == "asc" { "ASC" } else { "DESC" };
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
         ORDER BY time_updated {order_sql}, id {order_sql}
         LIMIT ?7"
    );

    let archived_flag = archived.map(|value| if value { 1_i64 } else { 0_i64 });
    let search_pattern = search.map(|value| format!("%{value}%"));
    let mut statement = connection.prepare(&sql)?;
    let rows = statement.query_map(
        params![project, directory, archived_flag, search_pattern, parent_id, subpath, i64::from(limit)],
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
            if let Some(value) = subpath {
                item.insert("subpath".into(), json!(value));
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
            if let Some(value) = title {
                item.insert("title".into(), json!(value));
            }
            if let Some(value) = agent {
                item.insert("agent".into(), json!(value));
            }
            put_optional(&mut item, "model", model);
            put_optional(&mut item, "permissions", permissions);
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

    let data = rows.collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(json!({"data": data, "cursor": {}}))
}
