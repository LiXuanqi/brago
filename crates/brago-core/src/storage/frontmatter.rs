//! Apply edits to the original YAML syntax tree. Serde remains authoritative
//! for typed values, while the syntax tree keeps comments and custom fields.
use super::{Error, InvalidInput, decode};
use serde::{Serialize, de::DeserializeOwned};
use serde_yaml_ng::{Mapping, Value};
use yaml_edit::{Document, YamlFile};

pub(super) fn fields<T: Serialize>(record: &T) -> Result<(Mapping, String), Error> {
    let Value::Mapping(mut map) = serde_yaml_ng::to_value(record).map_err(|_| InvalidInput)? else {
        return Err(InvalidInput);
    };
    let Some(Value::String(content)) = map.remove("content") else {
        return Err(InvalidInput);
    };
    Ok((map, content))
}

fn patch(
    target: &yaml_edit::Mapping,
    source: &yaml_edit::Mapping,
    old: &Mapping,
    new: &Mapping,
) -> Result<(), Error> {
    for (key, value) in new {
        let previous = old.get(key);
        if previous == Some(value) {
            continue;
        }
        let name = key.as_str().ok_or(InvalidInput)?;
        let replacement = source.get(name).ok_or(InvalidInput)?;
        // Update nested records in place, including individual evidence
        // and citation fields, to leave unrelated metadata untouched.
        match (previous, value) {
            (Some(Value::Mapping(before)), Value::Mapping(after)) => {
                if let Some(mapping) = target.get_mapping(name) {
                    patch(
                        &mapping,
                        replacement.as_mapping().ok_or(InvalidInput)?,
                        before,
                        after,
                    )?;
                } else {
                    target.set(name, replacement);
                }
            }
            (Some(Value::Sequence(before)), Value::Sequence(after))
                if !before.is_empty()
                    && before.len() <= after.len()
                    && after.iter().all(Value::is_mapping) =>
            {
                let list = target.get_sequence(name).ok_or(InvalidInput)?;
                let values = replacement.as_sequence().ok_or(InvalidInput)?;
                for (i, item) in after.iter().enumerate() {
                    let next = values.get(i).ok_or(InvalidInput)?;
                    if let Some(prior) = before.get(i) {
                        if prior != item {
                            patch(
                                list.get(i)
                                    .as_ref()
                                    .and_then(|v| v.as_mapping())
                                    .ok_or(InvalidInput)?,
                                next.as_mapping().ok_or(InvalidInput)?,
                                prior.as_mapping().ok_or(InvalidInput)?,
                                item.as_mapping().ok_or(InvalidInput)?,
                            )?;
                        }
                    } else {
                        list.push(next);
                    }
                }
            }
            _ => target.set(name, replacement),
        }
    }
    Ok(())
}

pub(crate) fn rewrite<T: Serialize + DeserializeOwned>(
    raw: &str,
    next: &T,
) -> Result<String, Error> {
    let (before, old_body) = fields(&decode::<T>(raw)?)?;
    let (after, body) = fields(next)?;
    let nl = if raw.starts_with("---\r\n") {
        "\r\n"
    } else {
        "\n"
    };
    let normalized = raw.replace("\r\n", "\n");
    let (meta, old_text) = normalized
        .strip_prefix("---\n")
        .and_then(|s| s.split_once("\n---\n"))
        .ok_or(InvalidInput)?;
    let yaml: YamlFile = format!("{meta}\n").parse().map_err(|_| InvalidInput)?;
    let comments = |doc: &YamlFile| {
        doc.comments()
            .map(|c| c.text().to_owned())
            .collect::<Vec<_>>()
    };
    let saved = comments(&yaml);
    let source: Document = serde_yaml_ng::to_string(&after)
        .map_err(|_| InvalidInput)?
        .parse()
        .map_err(|_| InvalidInput)?;
    let target = yaml
        .document()
        .and_then(|d| d.as_mapping())
        .ok_or(InvalidInput)?;
    patch(
        &target,
        &source.as_mapping().ok_or(InvalidInput)?,
        &before,
        &after,
    )?;
    let updated = yaml.to_string();
    // A custom field may even be a YAML alias of an edited key. Refuse
    // an update if the edit would also change a user-owned value.
    let custom = |text: &str| -> Result<Mapping, Error> {
        let mut map: Mapping = serde_yaml_ng::from_str(text).map_err(|_| InvalidInput)?;
        map.retain(|k, _| !before.contains_key(k) && !after.contains_key(k));
        Ok(map)
    };
    if custom(meta)? != custom(&updated)? {
        return Err(InvalidInput);
    }
    let mut output = format!("---\n{updated}---\n");
    if old_body == body {
        output.push_str(old_text);
    } else {
        output.push_str(&body);
        output.push('\n');
    }
    // Never commit a rewrite that drops comments or changes the meaning
    // of a field due to differences between the two YAML parsers.
    if saved != comments(&yaml) || fields(&decode::<T>(&output)?)? != (after, body) {
        return Err(InvalidInput);
    }
    Ok(output.replace('\n', nl))
}
