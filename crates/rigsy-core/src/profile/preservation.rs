use toml::{Table, Value};

pub(super) fn unknown(raw: Table, known: &Table) -> Table {
    raw.into_iter()
        .filter_map(|(key, value)| {
            let extra = match known.get(&key) {
                Some(known) => remainder(value, known)?,
                None => value,
            };
            Some((key, extra))
        })
        .collect()
}

fn remainder(raw: Value, known: &Value) -> Option<Value> {
    match (raw, known) {
        (Value::Table(raw), Value::Table(known)) => {
            let extra = unknown(raw, known);
            (!extra.is_empty()).then_some(Value::Table(extra))
        }
        (Value::Array(raw), Value::Array(known)) if raw.len() == known.len() => {
            let extras: Vec<_> = raw
                .into_iter()
                .zip(known)
                .map(|(raw, known)| {
                    let mut extra = remainder(raw, known)?;
                    if let (Some(table), Some(name)) = (extra.as_table_mut(), known.get("name")) {
                        table.insert("name".into(), name.clone());
                    }
                    Some(extra)
                })
                .collect();
            extras.iter().any(Option::is_some).then(|| {
                Value::Array(
                    extras
                        .into_iter()
                        .map(|value| value.unwrap_or_else(|| Value::Table(Table::new())))
                        .collect(),
                )
            })
        }
        _ => None,
    }
}

pub(super) fn keep(known: &mut Table, extras: &Table) {
    keep_at(known, extras, &[]);
}

fn keep_at(known: &mut Table, extras: &Table, path: &[&str]) {
    for (key, value) in extras {
        if let Some(existing) = known.get_mut(key) {
            let mut child = path.to_vec();
            child.push(key);
            merge(existing, value, &child);
        } else if !removed_section(path, key) {
            known.insert(key.clone(), value.clone());
        }
    }
}

fn removed_section(path: &[&str], key: &str) -> bool {
    match path {
        [] => matches!(key, "devices" | "app_settings" | "macros"),
        ["devices"] => true,
        ["devices", _] => matches!(key, "headset" | "sound" | "live_pointer" |
            "lighting" | "onboard" | "buttons" | "pointer" | "pointer_fields"),
        _ => false,
    }
}

fn merge(known: &mut Value, extra: &Value, path: &[&str]) {
    match (known, extra) {
        (Value::Table(known), Value::Table(extra)) => keep_at(known, extra, path),
        (Value::Array(known), Value::Array(extra)) => {
            for (index, item) in known.iter_mut().enumerate() {
                let extra = if let Some(name) = item.get("name") {
                    extra.iter().find(|candidate| candidate.get("name") == Some(name))
                } else {
                    extra.get(index)
                };
                if let Some(extra) = extra {
                    merge(item, extra, path);
                }
            }
        }
        _ => {}
    }
}
