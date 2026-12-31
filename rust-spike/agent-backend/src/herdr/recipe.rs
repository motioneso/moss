//! Pure parsing of artifact recipe version 1 JSON into typed seam blocks.

use crate::*;
use serde_json::Value;

const MAX_DEPTH: usize = 32;
const MAX_BLOCKS: usize = 400;

fn opt_str(v: &Value, k: &str) -> Option<String> {
    v.get(k).and_then(Value::as_str).map(String::from)
}

fn scalar_text(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        Value::Number(n) => n.to_string(),
        Value::Bool(b) => b.to_string(),
        Value::Null => String::new(),
        other => other.to_string(),
    }
}

fn parse_align(s: &str) -> Option<TextAlign> {
    match s {
        "left" => Some(TextAlign::Left),
        "center" => Some(TextAlign::Center),
        "right" => Some(TextAlign::Right),
        _ => None,
    }
}

fn parse_image(v: &Value) -> Result<RecipeImage, BackendError> {
    let src = opt_str(v, "src")
        .filter(|s| !s.is_empty())
        .ok_or_else(|| BackendError::Refused("recipe image missing src".into()))?;
    Ok(RecipeImage {
        src,
        caption: opt_str(v, "caption"),
        width: v
            .get("w")
            .and_then(Value::as_u64)
            .and_then(|n| u32::try_from(n).ok()),
        height: v
            .get("h")
            .and_then(Value::as_u64)
            .and_then(|n| u32::try_from(n).ok()),
    })
}

fn parse_blocks(
    arr: &[Value],
    depth: usize,
    count: &mut usize,
) -> Result<Vec<RecipeBlock>, BackendError> {
    if depth > MAX_DEPTH {
        return Err(BackendError::Refused("recipe nesting too deep".into()));
    }
    let mut out = Vec::with_capacity(arr.len());
    for item in arr {
        *count += 1;
        if *count > MAX_BLOCKS {
            return Err(BackendError::Refused("recipe has too many blocks".into()));
        }
        let id = opt_str(item, "id");
        let block_type = item.get("type").and_then(Value::as_str).unwrap_or("");
        let kind = match block_type {
            "heading" => BlockKind::Heading {
                text: opt_str(item, "text").unwrap_or_default(),
                level: item
                    .get("level")
                    .and_then(Value::as_u64)
                    .map(|l| l.clamp(1, 3) as u8)
                    .unwrap_or(2),
            },
            "text" => BlockKind::Text {
                md: opt_str(item, "md").unwrap_or_default(),
            },
            "list" => BlockKind::List {
                items: item
                    .get("items")
                    .and_then(Value::as_array)
                    .map(|a| a.iter().map(scalar_text).collect())
                    .unwrap_or_default(),
                ordered: item
                    .get("ordered")
                    .and_then(Value::as_bool)
                    .unwrap_or(false),
            },
            "table" => {
                let columns = item
                    .get("columns")
                    .and_then(Value::as_array)
                    .map(|cols| {
                        cols.iter()
                            .map(|c| match c {
                                Value::String(label) => TableColumn {
                                    label: label.clone(),
                                    align: None,
                                },
                                Value::Object(_) => TableColumn {
                                    label: opt_str(c, "label").unwrap_or_default(),
                                    align: opt_str(c, "align").as_deref().and_then(parse_align),
                                },
                                other => TableColumn {
                                    label: scalar_text(other),
                                    align: None,
                                },
                            })
                            .collect()
                    })
                    .unwrap_or_default();
                let rows = item
                    .get("rows")
                    .and_then(Value::as_array)
                    .map(|rs| {
                        rs.iter()
                            .filter_map(Value::as_array)
                            .map(|r| r.iter().map(scalar_text).collect())
                            .collect()
                    })
                    .unwrap_or_default();
                BlockKind::Table { columns, rows }
            }
            "chart" => match item.get("kind").and_then(Value::as_str) {
                Some("bar") | Some("line") | Some("pie") => {
                    let kind = match item.get("kind").and_then(Value::as_str) {
                        Some("bar") => ChartKind::Bar,
                        Some("line") => ChartKind::Line,
                        _ => ChartKind::Pie,
                    };
                    let labels = item
                        .get("labels")
                        .and_then(Value::as_array)
                        .map(|a| a.iter().map(scalar_text).collect())
                        .unwrap_or_default();
                    let series = item
                        .get("series")
                        .and_then(Value::as_array)
                        .map(|a| {
                            a.iter()
                                .map(|s| ChartSeries {
                                    name: opt_str(s, "name"),
                                    values: s
                                        .get("values")
                                        .and_then(Value::as_array)
                                        .map(|vs| vs.iter().filter_map(Value::as_f64).collect())
                                        .unwrap_or_default(),
                                })
                                .collect()
                        })
                        .unwrap_or_default();
                    BlockKind::Chart {
                        kind,
                        labels,
                        series,
                    }
                }
                _ => BlockKind::Unknown {
                    block_type: "chart".to_string(),
                },
            },
            "stats" => {
                let items = item
                    .get("items")
                    .and_then(Value::as_array)
                    .map(|a| {
                        a.iter()
                            .map(|x| StatItem {
                                label: opt_str(x, "label").unwrap_or_default(),
                                value: x.get("value").map(scalar_text).unwrap_or_default(),
                                note: opt_str(x, "note"),
                            })
                            .collect()
                    })
                    .unwrap_or_default();
                BlockKind::Stats { items }
            }
            "image" => BlockKind::Image(parse_image(item)?),
            "pair" => {
                let before = item
                    .get("before")
                    .ok_or_else(|| BackendError::Refused("recipe pair missing before".into()))?;
                let after = item
                    .get("after")
                    .ok_or_else(|| BackendError::Refused("recipe pair missing after".into()))?;
                BlockKind::Pair {
                    before: parse_image(before)?,
                    after: parse_image(after)?,
                }
            }
            "code" => BlockKind::Code {
                text: opt_str(item, "text").unwrap_or_default(),
                lang: opt_str(item, "lang"),
            },
            "callout" => {
                let tone = match item.get("tone").and_then(Value::as_str).unwrap_or("info") {
                    "good" => CalloutTone::Good,
                    "warn" => CalloutTone::Warn,
                    "bad" => CalloutTone::Bad,
                    _ => CalloutTone::Info,
                };
                BlockKind::Callout {
                    tone,
                    title: opt_str(item, "title"),
                    md: opt_str(item, "md"),
                }
            }
            "columns" => {
                let cols_raw = item
                    .get("columns")
                    .and_then(Value::as_array)
                    .map(Vec::as_slice)
                    .unwrap_or(&[]);
                let mut columns = Vec::with_capacity(cols_raw.len());
                for c in cols_raw {
                    let sub = c.as_array().map(Vec::as_slice).unwrap_or(&[]);
                    columns.push(parse_blocks(sub, depth + 1, count)?);
                }
                BlockKind::Columns { columns }
            }
            "tabs" => {
                let tabs_raw = item
                    .get("tabs")
                    .and_then(Value::as_array)
                    .map(Vec::as_slice)
                    .unwrap_or(&[]);
                let mut tabs = Vec::with_capacity(tabs_raw.len());
                for t in tabs_raw {
                    let sub = t
                        .get("blocks")
                        .and_then(Value::as_array)
                        .map(Vec::as_slice)
                        .unwrap_or(&[]);
                    tabs.push(RecipeTab {
                        label: opt_str(t, "label").unwrap_or_default(),
                        blocks: parse_blocks(sub, depth + 1, count)?,
                    });
                }
                BlockKind::Tabs { tabs }
            }
            "details" => {
                let sub = item
                    .get("blocks")
                    .and_then(Value::as_array)
                    .map(Vec::as_slice)
                    .unwrap_or(&[]);
                BlockKind::Details {
                    summary: opt_str(item, "summary").unwrap_or_default(),
                    blocks: parse_blocks(sub, depth + 1, count)?,
                }
            }
            "divider" => BlockKind::Divider,
            "choice" => {
                let options = item
                    .get("options")
                    .and_then(Value::as_array)
                    .map(|a| {
                        a.iter()
                            .map(|o| ChoiceOption {
                                label: opt_str(o, "label").unwrap_or_default(),
                                description: opt_str(o, "description"),
                            })
                            .collect()
                    })
                    .unwrap_or_default();
                BlockKind::Choice {
                    question: opt_str(item, "question").unwrap_or_default(),
                    options,
                }
            }
            "form" => {
                let fields = item
                    .get("fields")
                    .and_then(Value::as_array)
                    .map(|a| {
                        a.iter()
                            .map(|f| {
                                let kind =
                                    match f.get("kind").and_then(Value::as_str).unwrap_or("text") {
                                        "textarea" => FormFieldKind::Textarea,
                                        "select" => FormFieldKind::Select,
                                        "checkbox" => FormFieldKind::Checkbox,
                                        _ => FormFieldKind::Text,
                                    };
                                FormField {
                                    name: opt_str(f, "name").unwrap_or_default(),
                                    label: opt_str(f, "label"),
                                    kind,
                                    options: f
                                        .get("options")
                                        .and_then(Value::as_array)
                                        .map(|opts| opts.iter().map(scalar_text).collect())
                                        .unwrap_or_default(),
                                }
                            })
                            .collect()
                    })
                    .unwrap_or_default();
                BlockKind::Form {
                    title: opt_str(item, "title"),
                    fields,
                    submit: opt_str(item, "submit"),
                }
            }
            "button" => BlockKind::Button {
                label: opt_str(item, "label").unwrap_or_default(),
                reply: opt_str(item, "reply").unwrap_or_default(),
            },
            other => BlockKind::Unknown {
                block_type: other.to_string(),
            },
        };
        out.push(RecipeBlock { id, kind });
    }
    Ok(out)
}

/// Parses a recipe JSON document (version 1) into typed blocks. Unknown block types become
/// `BlockKind::Unknown` so the viewer can render a plain fallback and still draw the rest.
pub fn parse_recipe(v: &Value) -> Result<Recipe, BackendError> {
    let version = v
        .get("recipe")
        .and_then(Value::as_u64)
        .and_then(|n| u32::try_from(n).ok())
        .ok_or_else(|| BackendError::Refused("missing recipe version".into()))?;
    if version != 1 {
        return Err(BackendError::Refused(format!(
            "unsupported recipe version {version}"
        )));
    }
    let blocks_raw = v
        .get("blocks")
        .and_then(Value::as_array)
        .ok_or_else(|| BackendError::Refused("recipe missing blocks".into()))?;
    let mut count = 0;
    let blocks = parse_blocks(blocks_raw, 0, &mut count)?;
    Ok(Recipe { version, blocks })
}
