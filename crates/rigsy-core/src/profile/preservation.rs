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
                .map(|(raw, known)| remainder(raw, known))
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
    for (key, value) in extras {
        if let Some(existing) = known.get_mut(key) {
            merge(existing, value);
        } else {
            known.insert(key.clone(), value.clone());
        }
    }
}

fn merge(known: &mut Value, extra: &Value) {
    match (known, extra) {
        (Value::Table(known), Value::Table(extra)) => keep(known, extra),
        (Value::Array(known), Value::Array(extra)) => {
            for (known, extra) in known.iter_mut().zip(extra) {
                merge(known, extra);
            }
        }
        _ => {}
    }
}
