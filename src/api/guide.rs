use super::Entry;
use serde::Deserialize;
use std::collections::BTreeMap;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Guide {
    signatures: Vec<String>,
    requires: String,
    cost: String,
    example: Vec<String>,
    #[serde(default)]
    input: Vec<String>,
    output: Vec<String>,
}

impl Guide {
    fn markdown(&self) -> String {
        let mut text = format!(
            "\n\n前提条件　{}\n\n計算量　{}\n\n```rusk\n{}\n```",
            self.requires,
            self.cost,
            self.example.join("\n")
        );
        for (label, lines) in [("入力", &self.input), ("出力", &self.output)] {
            if !lines.is_empty() {
                text.push_str(&format!(
                    "\n\n{label}\n\n```text\n{}\n```",
                    lines.join("\n")
                ));
            }
        }
        text
    }
}

// Resolve inherited documentation before appending examples. The declaration
// may appear later in a different module. An explicit impl comment wins.
fn inherit_contracts(entries: &mut [Entry]) {
    let notes: BTreeMap<_, _> = entries
        .iter()
        .filter(|e| e.implemented.is_none() && !e.internal)
        .filter_map(|e| Some((e.qualified_name(), e.description.clone()?)))
        .collect();
    for e in entries.iter_mut().filter(|e| e.description.is_none()) {
        let Some(name) = &e.implemented else { continue };
        let key = if e.kind == "impl" {
            name.clone()
        } else {
            format!("{name}::{}", e.name)
        };
        e.description = notes.get(&key).cloned();
    }
}

// Use the public signature, including the enclosing type of fields and variants.
// Line numbers change when documentation comments are edited.
pub(super) fn attach(entries: &mut [Entry]) -> Result<(), String> {
    inherit_contracts(entries);
    let guides: Vec<Guide> = serde_json::from_str(include_str!("../../lib/api-guide.json"))
        .map_err(|e| format!("invalid API guide: {e}"))?;
    let mut declarations = BTreeMap::new();
    for entry in entries.iter_mut().filter(|entry| !entry.internal) {
        let key = match &entry.owner {
            Some(owner) => format!("{owner}::{}", entry.signature),
            None => entry.signature.clone(),
        };
        if declarations.insert(key.clone(), entry).is_some() {
            return Err(format!("ambiguous public declaration: {key}"));
        }
    }
    for guide in guides {
        let body = guide.markdown();
        for key in guide.signatures {
            let entry = declarations
                .remove(&key)
                .ok_or_else(|| format!("unknown or duplicate API guide signature: {key}"))?;
            entry.description.get_or_insert_default().push_str(&body);
        }
    }
    Ok(())
}
