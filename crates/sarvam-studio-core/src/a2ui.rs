//! `render_ui`: lets an agent show A2UI v0.9 surfaces. Operations are
//! checked here; anything malformed goes back to the model as an error.

use std::collections::HashSet;
use std::sync::{Arc, Mutex};

use async_trait::async_trait;
use sarvam_sdk::{Tool, ToolError};
use serde_json::{json, Map, Value};

use crate::events::{Sink, TeamEvent};

pub const VERSION: &str = "v0.9";
/// Surfaces without a catalog use this one; the chat page registers the
/// basic catalog under the same id.
pub const BASIC_CATALOG: &str = "https://a2ui.org/specification/v0_9/basic_catalog.json";
const MAX_BYTES: usize = 256 * 1024;
const MAX_COMPONENTS: usize = 500;

/// The A2UI basic catalog.
const COMPONENTS: &[&str] = &[
    "Text", "Image", "Icon", "Video", "AudioPlayer", "Row", "Column", "List", "Card", "Tabs", "Divider", "Modal", "Button",
    "CheckBox", "TextField", "DateTimeInput", "ChoicePicker", "Slider",
];

/// The type of one component prop, as the v0.9 basic catalog defines it.
#[derive(Clone, Copy)]
enum T {
    /// A string, `{"path"}` or `{"call"}`.
    Str,
    Num,
    Bool,
    StrList,
    PlainNum,
    PlainBool,
    PlainStr,
    /// One component id.
    Child,
    /// An array of ids, or `{"componentId", "path"}`.
    Children,
    Enum(&'static [&'static str]),
    Icon,
    Action,
    Checks,
    Tabs,
    Options,
    Accessibility,
}

/// `(prop, type, required)` for each component. Every component also takes
/// `weight` and `accessibility`. The renderer rejects any other prop.
fn props(kind: &str) -> &'static [(&'static str, T, bool)] {
    use T::*;
    const ALIGN: &[&str] = &["start", "center", "end", "stretch"];
    const JUSTIFY: &[&str] = &["start", "center", "end", "spaceBetween", "spaceAround", "spaceEvenly", "stretch"];
    match kind {
        "Text" => &[("text", Str, true), ("variant", Enum(&["h1", "h2", "h3", "h4", "h5", "caption", "body"]), false)],
        "Image" => &[
            ("url", Str, true),
            ("description", Str, false),
            ("fit", Enum(&["contain", "cover", "fill", "none", "scaleDown"]), false),
            ("variant", Enum(&["icon", "avatar", "smallFeature", "mediumFeature", "largeFeature", "header"]), false),
        ],
        "Icon" => &[("name", Icon, true)],
        "Video" => &[("url", Str, true)],
        "AudioPlayer" => &[("url", Str, true), ("description", Str, false)],
        "Row" | "Column" => &[("children", Children, true), ("justify", Enum(JUSTIFY), false), ("align", Enum(ALIGN), false)],
        "List" => &[("children", Children, true), ("direction", Enum(&["vertical", "horizontal"]), false), ("align", Enum(ALIGN), false)],
        "Card" => &[("child", Child, true)],
        "Tabs" => &[("tabs", Tabs, true)],
        "Modal" => &[("trigger", Child, true), ("content", Child, true)],
        "Divider" => &[("axis", Enum(&["horizontal", "vertical"]), false)],
        "Button" => &[("child", Child, true), ("action", Action, true), ("variant", Enum(&["default", "primary", "borderless"]), false), ("checks", Checks, false)],
        "TextField" => &[
            ("label", Str, true),
            ("value", Str, false),
            ("variant", Enum(&["longText", "number", "shortText", "obscured"]), false),
            ("validationRegexp", PlainStr, false),
            ("checks", Checks, false),
        ],
        "CheckBox" => &[("label", Str, true), ("value", Bool, true), ("checks", Checks, false)],
        "ChoicePicker" => &[
            ("options", Options, true),
            ("value", StrList, true),
            ("label", Str, false),
            ("variant", Enum(&["multipleSelection", "mutuallyExclusive"]), false),
            ("displayStyle", Enum(&["checkbox", "chips"]), false),
            ("filterable", PlainBool, false),
            ("checks", Checks, false),
        ],
        "Slider" => &[("value", Num, true), ("max", PlainNum, true), ("min", PlainNum, false), ("label", Str, false), ("checks", Checks, false)],
        "DateTimeInput" => &[
            ("value", Str, true),
            ("enableDate", PlainBool, false),
            ("enableTime", PlainBool, false),
            ("min", Str, false),
            ("max", Str, false),
            ("label", Str, false),
            ("checks", Checks, false),
        ],
        _ => &[],
    }
}

/// A short fix for the props models most often get wrong.
fn hint(kind: &str, prop: &str) -> &'static str {
    match (kind, prop) {
        (_, "style" | "color" | "fontSize" | "fontWeight" | "bold" | "className" | "css") => " There is no styling; use variant (Text: h1-h5, caption, body; Button: primary, borderless).",
        ("Card" | "Button", "children") => " It holds one child: set \"child\" to one id, and wrap several components in a Column or Row.",
        ("Row" | "Column" | "List", "child") => " Use \"children\": [\"id1\", \"id2\"].",
        ("Text", "value" | "content" | "label") => " Put the words in \"text\".",
        ("Button", "label" | "text") => " A Button shows its \"child\": make a Text component and give its id.",
        ("Button", "onClick" | "onPress") => " Use \"action\": {\"event\": {\"name\": \"...\"}}.",
        _ => "",
    }
}

fn is_binding(v: &Value) -> bool {
    v.as_object().is_some_and(|o| (o.len() == 1 && o.get("path").is_some_and(Value::is_string)) || o.get("call").is_some_and(Value::is_string))
}

/// Why `v` is not a `t`, or None.
fn wrong(t: T, v: &Value) -> Option<String> {
    let ok = match t {
        T::Str => v.is_string() || is_binding(v),
        T::Num => v.is_number() || is_binding(v),
        T::Bool => v.is_boolean() || is_binding(v),
        T::StrList => v.as_array().is_some_and(|a| a.iter().all(Value::is_string)) || is_binding(v),
        T::PlainNum => v.is_number(),
        T::PlainBool => v.is_boolean(),
        T::PlainStr => v.is_string(),
        T::Child => v.is_string(),
        T::Children => {
            v.as_array().is_some_and(|a| a.iter().all(Value::is_string))
                || v.as_object().is_some_and(|o| o.len() == 2 && o.get("componentId").is_some_and(Value::is_string) && o.get("path").is_some_and(Value::is_string))
        }
        T::Enum(e) => v.as_str().is_some_and(|s| e.contains(&s)),
        T::Icon => v.is_string() || is_binding(v) || v.get("svgPath").is_some_and(Value::is_string),
        T::Action => {
            let event = v.get("event").filter(|_| v.as_object().is_some_and(|o| o.len() == 1));
            event.is_some_and(|e| e.get("name").is_some_and(Value::is_string) && e.as_object().is_some_and(|o| o.keys().all(|k| k == "name" || k == "context")))
                || v.get("functionCall").is_some_and(|f| f.get("call").is_some_and(Value::is_string))
        }
        T::Checks => v.as_array().is_some_and(|a| a.iter().all(|c| c.get("message").is_some_and(Value::is_string) && c.get("condition").is_some())),
        T::Tabs => v.as_array().is_some_and(|a| !a.is_empty() && a.iter().all(|t| t.get("child").is_some_and(Value::is_string) && t.get("title").is_some_and(|x| wrong(T::Str, x).is_none()))),
        T::Options => v.as_array().is_some_and(|a| a.iter().all(|o| o.get("value").is_some_and(Value::is_string) && o.get("label").is_some_and(|x| wrong(T::Str, x).is_none()))),
        T::Accessibility => v.as_object().is_some_and(|o| o.iter().all(|(k, x)| (k == "label" || k == "description") && wrong(T::Str, x).is_none())),
    };
    if ok {
        return None;
    }
    Some(match t {
        T::Str => "a string or {\"path\": \"/x\"}".into(),
        T::Num => "a number or {\"path\": \"/x\"}".into(),
        T::Bool => "true, false or {\"path\": \"/x\"}".into(),
        T::StrList => "an array of strings or {\"path\": \"/x\"}".into(),
        T::PlainNum => "a number".into(),
        T::PlainBool => "true or false".into(),
        T::PlainStr => "a string".into(),
        T::Child => "one component id (a string)".into(),
        T::Children => "an array of component ids, or {\"componentId\": \"...\", \"path\": \"/list\"}".into(),
        T::Enum(e) => format!("one of {}", e.join(", ")),
        T::Icon => "an icon name such as \"star\", \"check\", \"info\" or \"shoppingCart\"".into(),
        T::Action => "{\"event\": {\"name\": \"...\", \"context\": {...}}}".into(),
        T::Checks => "an array of {\"condition\": ..., \"message\": \"...\"}".into(),
        T::Tabs => "a non-empty array of {\"title\": \"...\", \"child\": \"id\"}".into(),
        T::Options => "an array of {\"label\": \"...\", \"value\": \"...\"}".into(),
        T::Accessibility => "{\"label\": \"...\", \"description\": \"...\"}".into(),
    })
}

/// Check one component's props against the catalog.
fn check_props(id: &str, kind: &str, c: &Map<String, Value>) -> Result<(), String> {
    let spec = props(kind);
    let allowed = || {
        let mut names: Vec<&str> = spec.iter().map(|(n, _, _)| *n).collect();
        names.extend(["weight", "accessibility"]);
        names.join(", ")
    };
    for (k, v) in c {
        if matches!(k.as_str(), "id" | "component") {
            continue;
        }
        let t = match k.as_str() {
            "weight" => T::PlainNum,
            "accessibility" => T::Accessibility,
            _ => match spec.iter().find(|(n, _, _)| n == k) {
                Some((_, t, _)) => *t,
                None => return Err(format!("component '{id}' ({kind}) has no prop '{k}'; it takes {}.{}", allowed(), hint(kind, k))),
            },
        };
        if let Some(want) = wrong(t, v) {
            return Err(format!("component '{id}' ({kind}): '{k}' must be {want}"));
        }
    }
    if let Some((n, _, _)) = spec.iter().find(|(n, _, req)| *req && !c.contains_key(*n)) {
        return Err(format!("component '{id}' ({kind}) needs '{n}'.{}", hint(kind, if *n == "child" { "children" } else { n })));
    }
    Ok(())
}

/// Ids a component refers to.
fn refs(c: &Value) -> Vec<&str> {
    let mut out: Vec<&str> = ["child", "trigger", "content"].iter().filter_map(|k| c.get(*k).and_then(Value::as_str)).collect();
    match c.get("children") {
        Some(Value::Array(a)) => out.extend(a.iter().filter_map(Value::as_str)),
        Some(o) => out.extend(o.get("componentId").and_then(Value::as_str)),
        None => {}
    }
    out.extend(c.get("tabs").and_then(Value::as_array).into_iter().flatten().filter_map(|t| t.get("child").and_then(Value::as_str)));
    out
}
const OPS: &[&str] = &["createSurface", "updateComponents", "updateDataModel", "deleteSurface"];

/// The fields each operation may have (renderers reject others).
fn fields(op: &str) -> &'static [&'static str] {
    match op {
        "createSurface" => &["surfaceId", "catalogId", "theme", "sendDataModel", "components", "dataModel"],
        "updateComponents" => &["surfaceId", "components"],
        "updateDataModel" => &["surfaceId", "path", "value"],
        _ => &["surfaceId"],
    }
}

/// Check `ops` and fill in `version`. `known` holds surfaces created earlier.
pub fn check(ops: &Value, all: &mut HashSet<String>) -> Result<Vec<Value>, String> {
    let known = &*all;
    let Some(list) = ops.as_array().filter(|l| !l.is_empty()) else {
        return Err("operations must be a non-empty array".into());
    };
    if ops.to_string().len() > MAX_BYTES {
        return Err(format!("operations are larger than {} KB", MAX_BYTES / 1024));
    }
    let mut out = Vec::with_capacity(list.len());
    let mut next = known.clone();
    let known = &mut next;
    for (i, op) in list.iter().enumerate() {
        let at = |m: String| format!("operation {i}: {m}");
        let Some(obj) = op.as_object() else { return Err(at("must be an object".into())) };
        if let Some(v) = obj.get("version").filter(|v| v.as_str() != Some(VERSION)) {
            return Err(at(format!("version must be \"{VERSION}\", not {v}")));
        }
        let names: Vec<&String> = obj.keys().filter(|k| *k != "version").collect();
        let [name] = names[..] else { return Err(at(format!("needs exactly one of {}", OPS.join(", ")))) };
        if !OPS.contains(&name.as_str()) {
            return Err(at(format!("unknown operation '{name}'; use one of {}", OPS.join(", "))));
        }
        let body = obj[name.as_str()].as_object().ok_or_else(|| at(format!("{name} must be an object")))?;
        if let Some(k) = body.keys().find(|k| !fields(name).contains(&k.as_str())) {
            return Err(at(format!("{name} has no field '{k}'; it takes {}", fields(name).join(", "))));
        }
        let surface = body.get("surfaceId").and_then(Value::as_str).filter(|s| !s.is_empty());
        let surface = surface.ok_or_else(|| at(format!("{name}.surfaceId is required")))?.to_string();
        match name.as_str() {
            "createSurface" => {
                if body.contains_key("components") {
                    components(body).map_err(at)?;
                }
                known.insert(surface);
            }
            _ if !known.contains(&surface) => return Err(at(format!("surface '{surface}' was not created; send createSurface first"))),
            "updateComponents" => components(body).map_err(at)?,
            "deleteSurface" => {
                known.remove(&surface);
            }
            _ => {}
        }
        let mut body = body.clone();
        if name == "createSurface" && !body.contains_key("catalogId") {
            body.insert("catalogId".into(), json!(BASIC_CATALOG));
        }
        let mut fixed = Map::new();
        fixed.insert("version".into(), json!(VERSION));
        fixed.insert(name.clone(), Value::Object(body));
        out.push(Value::Object(fixed));
    }
    *all = next;
    Ok(out)
}

fn components(body: &Map<String, Value>) -> Result<(), String> {
    let list = body.get("components").and_then(Value::as_array).ok_or("components must be an array")?;
    if list.len() > MAX_COMPONENTS {
        return Err(format!("at most {MAX_COMPONENTS} components"));
    }
    let mut ids = HashSet::new();
    for c in list {
        let id = c.get("id").and_then(Value::as_str).ok_or("every component needs a string id")?;
        if !ids.insert(id) {
            return Err(format!("component id '{id}' is used twice"));
        }
        let kind = c.get("component").and_then(Value::as_str).ok_or_else(|| format!("component '{id}' needs a \"component\" name"))?;
        if !COMPONENTS.contains(&kind) {
            return Err(format!("component '{id}': unknown type '{kind}'; use one of {}", COMPONENTS.join(", ")));
        }
        check_props(id, kind, c.as_object().ok_or("every component must be an object")?)?;
    }
    for c in list {
        if let Some(r) = refs(c).into_iter().find(|r| !ids.contains(r)) {
            return Err(format!("component '{}' refers to missing child '{r}'", c["id"].as_str().unwrap_or_default()));
        }
    }
    Ok(())
}

/// The tool. One per agent run; surfaces are shared across the team run.
pub struct RenderUi {
    pub agent: String,
    pub sink: Sink,
    pub surfaces: Arc<Mutex<HashSet<String>>>,
}

#[async_trait]
impl Tool for RenderUi {
    fn name(&self) -> &str {
        "render_ui"
    }
    fn description(&self) -> &str {
        "Show the user an interactive UI (cards, lists, forms, buttons) using A2UI v0.9 operations. Send createSurface \
         {surfaceId}, then updateComponents {surfaceId, components}: a flat list where each item is {\"id\", \"component\", ...props}, \
         the top one has id \"root\", and containers refer to other ids. Then updateDataModel {surfaceId, path, value} if you bind \
         values with {\"path\": \"/x\"}. Only these props exist (no style, color or other keys):\n\
         Text {text, variant?: h1|h2|h3|h4|h5|caption|body}\n\
         Row/Column {children: [ids], justify?, align?}; List {children: [ids], direction?: vertical|horizontal}\n\
         Card {child: one id}  (wrap several in a Column)\n\
         Button {child: id of a Text, action: {event: {name}}, variant?: default|primary|borderless}\n\
         Image {url, description?, fit?, variant?}; Icon {name}; Divider {axis?}; Tabs {tabs: [{title, child}]}; Modal {trigger, content}\n\
         TextField {label, value?, variant?: shortText|longText|number|obscured}; CheckBox {label, value}\n\
         ChoicePicker {options: [{label, value}], value: [strings], variant?}; Slider {value, max, min?}; DateTimeInput {value, enableDate?, enableTime?}\n\
         Example card: [{\"id\":\"root\",\"component\":\"Card\",\"child\":\"col\"},{\"id\":\"col\",\"component\":\"Column\",\"children\":[\"t\",\"b\"]},\
         {\"id\":\"t\",\"component\":\"Text\",\"text\":\"Pro plan\",\"variant\":\"h3\"},{\"id\":\"b\",\"component\":\"Button\",\"child\":\"bl\",\
         \"action\":{\"event\":{\"name\":\"choose_pro\"}},\"variant\":\"primary\"},{\"id\":\"bl\",\"component\":\"Text\",\"text\":\"Choose\"}]. \
         If this tool returns an error, fix exactly what it says and call it again. Use it when a UI is clearer than text."
    }
    fn parameters_schema(&self) -> Value {
        json!({
            "type": "object",
            "properties": {"operations": {"type": "array", "items": {"type": "object"}, "description": "A2UI v0.9 operations, in order."}},
            "required": ["operations"]
        })
    }
    async fn execute(&self, args: Value) -> Result<String, ToolError> {
        let ops = {
            let mut known = self.surfaces.lock().unwrap_or_else(|p| p.into_inner());
            check(&args["operations"], &mut known).map_err(ToolError::InvalidArguments)?
        };
        (self.sink)(TeamEvent::Ui { agent: self.agent.clone(), operations: ops });
        Ok("Shown to the user.".into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn card() -> Value {
        json!([
            {"createSurface": {"surfaceId": "s1"}},
            {"updateComponents": {"surfaceId": "s1", "components": [
                {"id": "root", "component": "Card", "child": "t"},
                {"id": "t", "component": "Text", "text": {"path": "/total"}}
            ]}},
            {"version": "v0.9", "updateDataModel": {"surfaceId": "s1", "path": "/", "value": {"total": "$42"}}}
        ])
    }

    #[test]
    fn good_surface_passes_and_gets_a_version() {
        let ops = check(&card(), &mut HashSet::new()).unwrap();
        assert!(ops.iter().all(|o| o["version"] == VERSION));
    }

    #[test]
    fn bad_operations_say_what_to_fix() {
        let err = |v: Value| check(&v, &mut HashSet::new()).unwrap_err();
        assert!(err(json!([])).contains("non-empty"));
        assert!(err(json!([{"paint": {"surfaceId": "s"}}])).contains("unknown operation"));
        assert!(err(json!([{"updateComponents": {"surfaceId": "s", "components": []}}])).contains("createSurface first"));
        let mut bad = card();
        bad[1]["updateComponents"]["components"][1]["component"] = json!("Script");
        assert!(err(bad).contains("unknown type 'Script'"));
        let mut missing = card();
        missing[1]["updateComponents"]["components"][0]["child"] = json!("nope");
        assert!(err(missing).contains("missing child 'nope'"));
        assert!(err(json!([{"version": "v2", "createSurface": {"surfaceId": "s"}}])).contains("version"));
        assert!(err(json!([{"createSurface": {"surfaceId": "s"}}, {"updateDataModel": {"surfaceId": "s", "contents": {}}}])).contains("no field 'contents'"));
    }

    fn surface(components: Value) -> Result<Vec<Value>, String> {
        check(&json!([{"createSurface": {"surfaceId": "s"}}, {"updateComponents": {"surfaceId": "s", "components": components}}]), &mut HashSet::new())
    }

    #[test]
    fn props_the_renderer_rejects_are_caught_here() {
        // The two mistakes the chat page showed.
        let e = surface(json!([{"id": "root", "component": "Text", "text": "Hi", "style": {"bold": true}}])).unwrap_err();
        assert!(e.contains("no prop 'style'") && e.contains("variant"), "{e}");
        let e = surface(json!([{"id": "root", "component": "Card", "children": ["t"]}, {"id": "t", "component": "Text", "text": "x"}])).unwrap_err();
        assert!(e.contains("no prop 'children'") && e.contains("\"child\""), "{e}");

        let e = surface(json!([{"id": "root", "component": "Card"}])).unwrap_err();
        assert!(e.contains("needs 'child'"), "{e}");
        let e = surface(json!([{"id": "root", "component": "Text", "text": "x", "variant": "title"}])).unwrap_err();
        assert!(e.contains("'variant' must be one of h1"), "{e}");
        let e = surface(json!([{"id": "root", "component": "Button", "child": "l", "action": {"name": "go"}}, {"id": "l", "component": "Text", "text": "Go"}])).unwrap_err();
        assert!(e.contains("'action' must be"), "{e}");
        let e = surface(json!([{"id": "root", "component": "Column", "children": ["a", "ghost"]}, {"id": "a", "component": "Divider"}])).unwrap_err();
        assert!(e.contains("missing child 'ghost'"), "{e}");
        let e = check(&json!([{"createSurface": {"surfaceId": "s", "components": [{"id": "root", "component": "Row", "child": "x"}]}}]), &mut HashSet::new()).unwrap_err();
        assert!(e.contains("no prop 'child'"), "{e}");
    }

    #[test]
    fn the_examples_in_the_tool_description_pass() {
        let ok = surface(json!([
            {"id": "root", "component": "Card", "child": "col"},
            {"id": "col", "component": "Column", "children": ["t", "b", "pick", "list"], "align": "start"},
            {"id": "t", "component": "Text", "text": {"path": "/title"}, "variant": "h3"},
            {"id": "b", "component": "Button", "child": "bl", "action": {"event": {"name": "choose", "context": {"plan": "pro"}}}, "variant": "primary"},
            {"id": "bl", "component": "Text", "text": "Choose"},
            {"id": "pick", "component": "ChoicePicker", "options": [{"label": "Monthly", "value": "m"}], "value": {"path": "/period"}},
            {"id": "list", "component": "List", "children": {"componentId": "item", "path": "/items"}},
            {"id": "item", "component": "Icon", "name": "star", "weight": 1, "accessibility": {"label": "Star"}}
        ]));
        assert!(ok.is_ok(), "{ok:?}");
    }
}
