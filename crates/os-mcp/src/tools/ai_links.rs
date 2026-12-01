//! STUB(M4-C02): cost-class wrapper for internal_link_suggestions; no network or consent mutation.
use crate::{Tool, ToolClass, ToolContext, ToolError, ToolOutput};
use serde_json::{json, Value};
pub struct AiTool;
impl Tool for AiTool {
    // PLUGIN-N1: Platzhalter bis M4-C02, nicht angeboten; mit dem fertigen Werkzeug auf `true` (Standard) stellen.
    fn available(&self) -> bool {
        false
    }
    fn name(&self) -> &'static str {
        "internal_link_suggestions"
    }
    fn class(&self) -> ToolClass {
        ToolClass::Cost
    }
    fn description(&self) -> &'static str {
        "AI task that is not available in this version: every call returns an error and contacts no service."
    }
    fn input_schema(&self) -> Value {
        json!({"type":"object","properties":{"crawl_id":{"type":"string"},"confirm":{"type":"boolean"}},"required":["crawl_id"],"additionalProperties":false})
    }
    fn call(&self, _: &ToolContext, _: Value) -> Result<ToolOutput, ToolError> {
        Err(ToolError::InvalidArguments(
            "STUB(M4-C02): AI task execution is not available".into(),
        ))
    }
}
