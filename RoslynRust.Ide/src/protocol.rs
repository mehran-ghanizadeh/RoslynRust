use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct DumpField {
    pub name: String,
    #[serde(default)]
    pub type_name: Option<String>,
    pub value: DumpNode,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct DumpNode {
    pub kind: String,
    #[serde(default)]
    pub label: Option<String>,
    #[serde(default)]
    pub type_name: Option<String>,
    #[serde(default)]
    pub value: Option<Value>,
    #[serde(default)]
    pub columns: Option<Vec<String>>,
    #[serde(default)]
    pub rows: Option<Vec<Vec<DumpNode>>>,
    #[serde(default)]
    pub fields: Option<Vec<DumpField>>,
    #[serde(default)]
    pub items: Option<Vec<DumpNode>>,
    #[serde(default)]
    pub truncated: Option<bool>,
    #[serde(default)]
    pub total_count: Option<usize>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct WorkspaceDiagnostic {
    pub line: usize,
    pub column: usize,
    pub offset: usize,
    pub length: usize,
    pub severity: String,
    pub id: String,
    pub message: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct WorkspaceCompletionItem {
    pub label: String,
    pub insert_text: String,
    pub kind: String,
    #[serde(default)]
    pub detail: Option<String>,
    pub filter_text: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct HoverSection {
    pub tag: String,
    pub text: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct HoverResult {
    #[serde(default)]
    pub sections: Vec<HoverSection>,
    #[serde(default)]
    pub text: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct HostCapabilities {
    #[serde(default)]
    pub diagnostics: bool,
    #[serde(default)]
    pub completion: bool,
    #[serde(default)]
    pub hover: bool,
    #[serde(default)]
    pub formatting: bool,
    #[serde(default)]
    pub structured_dump: bool,
    #[serde(default)]
    pub nuget: bool,
    #[serde(default)]
    pub code_from_data: bool,
    #[serde(default)]
    pub debugging: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct InitializeResult {
    pub host_version: String,
    pub runtime_version: String,
    #[serde(default)]
    pub default_imports: Vec<String>,
    pub capabilities: HostCapabilities,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct DocumentUpdateResult {
    #[serde(default)]
    pub diagnostics: Vec<WorkspaceDiagnostic>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct DocumentCompleteResult {
    #[serde(default)]
    pub items: Vec<WorkspaceCompletionItem>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct DocumentFormatResult {
    #[serde(default)]
    pub text: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct RunFinished {
    pub success: bool,
    pub elapsed_ms: u64,
    #[serde(default)]
    pub diagnostics: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct DebugPaused {
    pub line: usize,
    #[serde(default)]
    pub locals: Vec<DumpField>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct NuGetSearchItem {
    pub id: String,
    pub latest_version: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub authors: String,
    #[serde(default)]
    pub downloads: Option<i64>,
    #[serde(default)]
    pub tags: Vec<String>,
    #[serde(default)]
    pub frameworks: Vec<String>,
    #[serde(default)]
    pub prefix_reserved: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct NuGetSearchResult {
    #[serde(default)]
    pub items: Vec<NuGetSearchItem>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct NuGetVersionsResult {
    pub package_id: String,
    #[serde(default)]
    pub versions: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct NuGetReadmeResult {
    #[serde(default)]
    pub markdown: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
#[allow(dead_code)]
pub struct NuGetCacheStatsResult {
    pub package_count: usize,
    pub total_bytes: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct CodeFromDataResult {
    pub code: String,
}

#[derive(Debug, Clone)]
pub enum HostEvent {
    Initialized(InitializeResult),
    Diagnostics {
        uri: String,
        diagnostics: Vec<WorkspaceDiagnostic>,
    },
    Completions {
        uri: String,
        offset: usize,
        items: Vec<WorkspaceCompletionItem>,
    },
    Hover {
        uri: String,
        offset: usize,
        result: HoverResult,
    },
    CompletionDescription {
        uri: String,
        label: String,
        text: Option<String>,
    },
    Formatted {
        uri: String,
        text: Option<String>,
    },
    RunStatus(String),
    OutputText(String),
    OutputDump {
        node: DumpNode,
        marker_id: Option<String>,
    },
    OutputReplace {
        marker_id: String,
        node: DumpNode,
    },
    DebugPaused(DebugPaused),
    RunFinished(RunFinished),
    NuGetSearchResults(Vec<NuGetSearchItem>),
    NuGetVersions {
        package_id: String,
        versions: Vec<String>,
    },
    NuGetReadme(Option<String>),
    NuGetCacheCleared {
        freed_bytes: u64,
    },
    CodeFromData(String),
    HostError(String),
    HostExited(String),
    /// Util.Input / Util.InputText / Util.MessageBox request from the running script.
    UtilInput(UtilInputRequest),
}

/// A dialog the running script asks the IDE to show.
#[derive(Debug, Clone, Default)]
pub struct UtilInputRequest {
    pub id: i64,
    /// string | text | int | long | byte | double | bool | date | datetime | message
    pub kind: String,
    pub title: String,
    pub prompt: String,
    /// Default value as display text.
    pub default_text: String,
    pub default_bool: bool,
    /// OK | OKCancel | YesNo | YesNoCancel
    pub buttons: String,
    /// None | Info | Warning | Error | Question
    pub icon: String,
    pub default_button: Option<String>,
}

impl UtilInputRequest {
    pub fn from_json(p: &serde_json::Value) -> Self {
        let st = |k: &str| p.get(k).and_then(|v| v.as_str()).map(|s| s.to_string());
        let def = p.get("default");
        let default_text = match def {
            Some(serde_json::Value::String(s)) => s.clone(),
            Some(serde_json::Value::Number(n)) => n.to_string(),
            Some(serde_json::Value::Bool(b)) => b.to_string(),
            _ => String::new(),
        };
        Self {
            id: p.get("id").and_then(|v| v.as_i64()).unwrap_or(-1),
            kind: st("type").unwrap_or_else(|| "string".into()),
            title: st("title").filter(|s| !s.is_empty()).unwrap_or_else(|| "Input".into()),
            prompt: st("prompt").unwrap_or_default(),
            default_text,
            default_bool: def.and_then(|v| v.as_bool()).unwrap_or(false),
            buttons: st("buttons").unwrap_or_else(|| "OKCancel".into()),
            icon: st("icon").unwrap_or_else(|| "None".into()),
            default_button: st("defaultButton"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn deserialize_dump_node_table() {
        let json = r#"{
            "kind": "table",
            "label": "Users",
            "typeName": "Anonymous[]",
            "columns": ["Id", "Name", "Active"],
            "rows": [
                [
                    {"kind": "primitive", "typeName": "int", "value": 1},
                    {"kind": "string", "typeName": "string", "value": "Alice"},
                    {"kind": "primitive", "typeName": "bool", "value": true}
                ]
            ],
            "totalCount": 1
        }"#;
        let node: DumpNode = serde_json::from_str(json).expect("valid DumpNode JSON");
        assert_eq!(node.kind, "table");
        assert_eq!(node.label.as_deref(), Some("Users"));
        assert_eq!(node.columns.as_ref().unwrap(), &vec!["Id", "Name", "Active"]);
        let rows = node.rows.as_ref().unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0][0].kind, "primitive");
        assert_eq!(rows[0][1].value, Some(Value::String("Alice".into())));
        assert_eq!(rows[0][2].value, Some(Value::Bool(true)));
        assert_eq!(node.total_count, Some(1));
    }

    #[test]
    fn deserialize_dump_node_object_and_error() {
        let json = r#"{
            "kind": "object",
            "label": "Config",
            "typeName": "AppConfig",
            "fields": [
                {"name": "Port", "typeName": "int", "value": {"kind": "primitive", "typeName": "int", "value": 8080}},
                {"name": "Note", "typeName": "string", "value": {"kind": "null"}}
            ]
        }"#;
        let node: DumpNode = serde_json::from_str(json).expect("valid object DumpNode");
        assert_eq!(node.kind, "object");
        let fields = node.fields.as_ref().unwrap();
        assert_eq!(fields.len(), 2);
        assert_eq!(fields[0].name, "Port");
        assert_eq!(fields[1].value.kind, "null");
    }
}

#[cfg(test)]
mod debug_protocol_tests {
    use super::*;

    #[test]
    fn debug_paused_notification_parses_line_and_nested_locals() {
        let params = serde_json::json!({
            "line": 7,
            "locals": [
                { "name": "total", "typeName": "int", "value": { "kind": "primitive", "typeName": "int", "value": 0 } },
                { "name": "person", "typeName": "Person", "value": { "kind": "object", "typeName": "Person", "fields": [
                    { "name": "Name", "typeName": "string", "value": { "kind": "string", "value": "Ana" } }
                ] } }
            ]
        });
        let paused: DebugPaused = serde_json::from_value(params).unwrap();
        assert_eq!(paused.line, 7);
        assert_eq!(paused.locals.len(), 2);
        assert_eq!(paused.locals[1].name, "person");
        let fields = paused.locals[1].value.fields.as_ref().unwrap();
        assert_eq!(fields[0].name, "Name");
    }

    #[test]
    fn debug_paused_without_locals_defaults_to_empty() {
        let paused: DebugPaused = serde_json::from_value(serde_json::json!({ "line": 2 })).unwrap();
        assert_eq!(paused.line, 2);
        assert!(paused.locals.is_empty());
    }
}
