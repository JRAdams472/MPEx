//! Conservative static dependency analysis for decision artifacts.
//!
//! Product search can reuse a composed eligibility outcome only when the
//! artifact cannot observe the candidate-volatile fields omitted from the
//! sharing projection. This module deliberately prefers false negatives
//! (less sharing) over false positives (incorrect sharing): dynamic access,
//! unfamiliar graph nodes, or output shapes that can leak the input disable
//! or constrain sharing.

use std::collections::{BTreeMap, BTreeSet};

use serde_json::Value;
use zen_expression::compiler::{FetchFastTarget, Opcode};
use zen_expression::{compile_expression, compile_unary_expression};

/// Product fields that identify the catalog execution but are often not
/// credit-policy inputs. They may be omitted from a sharing projection only
/// when static analysis proves the artifact never reads them.
pub const VOLATILE_PRODUCT_FIELDS: &[&str] = &[
    "agency",
    "code",
    "executionPath",
    "investor",
    "investorContentClass",
    "investorKind",
    "investorOwner",
    "rateSheetKey",
];

/// Static dependency facts for one compiled decision artifact.
#[derive(Debug, Clone, Default)]
pub struct DecisionDependencyProfile {
    /// False means the artifact shape is not safe for outcome reuse at all.
    pub shareable: bool,
    /// Volatile `product.*` fields the artifact can read.
    pub sensitive_product_fields: BTreeSet<String>,
    /// Whether the artifact can read the `variant` object.
    pub variant_sensitive: bool,
}

impl DecisionDependencyProfile {
    /// Empty dependency set used when a referenced thin/product decision is
    /// absent; its miss outcome cannot read request input.
    pub fn neutral() -> Self {
        Self {
            shareable: true,
            sensitive_product_fields: BTreeSet::new(),
            variant_sensitive: false,
        }
    }

    fn analyzable() -> Self {
        Self::neutral()
    }

    fn unshareable() -> Self {
        Self {
            shareable: false,
            sensitive_product_fields: BTreeSet::new(),
            variant_sensitive: true,
        }
    }

    pub fn merge(&mut self, other: &Self) {
        self.shareable = self.shareable && other.shareable;
        self.sensitive_product_fields
            .extend(other.sensitive_product_fields.iter().cloned());
        self.variant_sensitive = self.variant_sensitive || other.variant_sensitive;
    }

    fn mark_all_volatile_sensitive(&mut self) {
        self.sensitive_product_fields = VOLATILE_PRODUCT_FIELDS
            .iter()
            .map(|field| (*field).to_string())
            .collect();
        self.variant_sensitive = true;
    }

    fn mark_path(&mut self, segments: &[String]) {
        let Some(root) = segments.first() else {
            self.mark_all_volatile_sensitive();
            return;
        };
        match root.as_str() {
            "product" => {
                if segments.len() == 1 {
                    self.mark_all_volatile_sensitive();
                } else if VOLATILE_PRODUCT_FIELDS.contains(&segments[1].as_str()) {
                    self.sensitive_product_fields.insert(segments[1].clone());
                }
            }
            "variant" => {
                self.variant_sensitive = true;
            }
            _ => {}
        }
    }
}

/// Analyze the post-override JDM artifact that actually enters the loader.
/// The result is intentionally structural rather than a semantic proof: it
/// recognizes the graph shapes MPEx authors today and treats anything else
/// as unsafe for sharing.
pub fn analyze_decision_jdm(jdm: &Value) -> DecisionDependencyProfile {
    let Some(nodes) = jdm.get("nodes").and_then(Value::as_array) else {
        return DecisionDependencyProfile::unshareable();
    };
    let Some(edges) = jdm.get("edges").and_then(Value::as_array) else {
        return DecisionDependencyProfile::unshareable();
    };

    let mut profile = DecisionDependencyProfile::analyzable();
    let mut node_kinds = BTreeMap::new();
    let mut pass_through_nodes = BTreeSet::new();

    for node in nodes {
        let Some(id) = node.get("id").and_then(Value::as_str) else {
            return DecisionDependencyProfile::unshareable();
        };
        let Some(kind) = node.get("type").and_then(Value::as_str) else {
            return DecisionDependencyProfile::unshareable();
        };
        node_kinds.insert(id.to_string(), kind.to_string());
        match kind {
            "inputNode" | "outputNode" => {}
            "expressionNode" => {
                if node
                    .get("content")
                    .and_then(|content| content.get("passThrough"))
                    .and_then(Value::as_bool)
                    .unwrap_or(false)
                {
                    pass_through_nodes.insert(id.to_string());
                }
                if let Some(expressions) = node
                    .get("content")
                    .and_then(|content| content.get("expressions"))
                    .and_then(Value::as_array)
                {
                    for expression in expressions {
                        if let Some(source) = expression.get("value").and_then(Value::as_str) {
                            analyze_standard_source(source, &mut profile);
                        }
                    }
                }
            }
            "decisionTableNode" => {
                if let Some(content) = node.get("content") {
                    analyze_decision_table(content, &mut profile);
                }
            }
            // decisionNode/functionNode can hide nested input dependencies or
            // execute behavior this static model cannot prove. They may still
            // evaluate normally; they simply do not participate in sharing.
            _ => {
                profile.shareable = false;
            }
        }
    }

    if terminal_output_can_leak_input(&node_kinds, &pass_through_nodes, edges) {
        profile.shareable = false;
    }
    profile
}

fn analyze_decision_table(content: &Value, profile: &mut DecisionDependencyProfile) {
    let mut input_columns = BTreeSet::new();
    let mut output_columns = BTreeSet::new();
    if let Some(inputs) = content.get("inputs").and_then(Value::as_array) {
        for input in inputs {
            if let Some(id) = input.get("id").and_then(Value::as_str) {
                input_columns.insert(id.to_string());
            }
            if let Some(field) = input.get("field").and_then(Value::as_str) {
                analyze_standard_source(field, profile);
            }
        }
    }
    if let Some(outputs) = content.get("outputs").and_then(Value::as_array) {
        for output in outputs {
            if let Some(id) = output.get("id").and_then(Value::as_str) {
                output_columns.insert(id.to_string());
            }
        }
    }
    if let Some(rules) = content.get("rules").and_then(Value::as_array) {
        for rule in rules {
            let Some(rule_obj) = rule.as_object() else {
                continue;
            };
            for (column, cell) in rule_obj {
                if column == "_id" || column == "_description" {
                    continue;
                }
                let Some(source) = cell.as_str() else {
                    continue;
                };
                if output_columns.contains(column) {
                    // Output cells are complete expressions (often object
                    // literals), not unary input-test fragments.
                    analyze_standard_source(source, profile);
                } else if input_columns.contains(column) {
                    analyze_unary_source(source, profile);
                } else {
                    // Unknown columns are not part of the evaluated contract,
                    // but analyzing them as standard expressions is safer than
                    // trusting schema drift in a hand-authored artifact.
                    analyze_standard_source(source, profile);
                }
            }
        }
    }
}

fn analyze_standard_source(source: &str, profile: &mut DecisionDependencyProfile) {
    if source.trim().is_empty() {
        return;
    }
    match compile_expression(source) {
        Ok(compiled) => analyze_bytecode(compiled.bytecode().iter(), profile),
        Err(_) => analyze_source_fallback(source, profile),
    }
}

fn analyze_unary_source(source: &str, profile: &mut DecisionDependencyProfile) {
    if source.trim().is_empty() {
        return;
    }
    match compile_unary_expression(source) {
        Ok(compiled) => analyze_bytecode(compiled.bytecode().iter(), profile),
        // Some authored table cells use a complete boolean expression rather
        // than unary fragment syntax. That is still statically analyzable;
        // only sources neither parser accepts need the lexical fallback.
        Err(_) => match compile_expression(source) {
            Ok(compiled) => analyze_bytecode(compiled.bytecode().iter(), profile),
            Err(_) => analyze_source_fallback(source, profile),
        },
    }
}

/// Parse failures are not automatically sharing blockers: unary table cells
/// can be fragments by design. If the source never names a volatile root it
/// cannot directly depend on one; if it does, conservatively treat every
/// volatile field as sensitive.
fn analyze_source_fallback(source: &str, profile: &mut DecisionDependencyProfile) {
    if source_mentions_identifier(source, "$root")
        || source_mentions_identifier(source, "product")
        || source_mentions_identifier(source, "variant")
        || source.contains('[')
    {
        profile.mark_all_volatile_sensitive();
    }
}

/// Tokenizes just enough expression syntax to distinguish an identifier read
/// from the same word inside a string literal. This is only a fallback for
/// sources the zen parser cannot compile; quoted text must not turn
/// `source: 'product'` provenance into a false product dependency.
fn source_mentions_identifier(source: &str, wanted: &str) -> bool {
    let mut unquoted = String::with_capacity(source.len());
    let mut quote = None::<u8>;
    let mut escaped = false;
    for byte in source.bytes() {
        if let Some(active_quote) = quote {
            if escaped {
                escaped = false;
            } else if byte == b'\\' {
                escaped = true;
            } else if byte == active_quote {
                quote = None;
            }
            // Replace every quoted character with a delimiter so adjacent
            // identifiers cannot concatenate across the literal boundary.
            unquoted.push(' ');
            continue;
        }
        if matches!(byte, b'\'' | b'"' | b'`') {
            quote = Some(byte);
            unquoted.push(' ');
        } else {
            unquoted.push(byte as char);
        }
    }

    unquoted
        .split(|ch: char| !(ch.is_ascii_alphanumeric() || matches!(ch, '_' | '$')))
        .any(|token| token == wanted)
}

fn analyze_bytecode<'a>(
    opcodes: impl Iterator<Item = &'a Opcode>,
    profile: &mut DecisionDependencyProfile,
) {
    for opcode in opcodes {
        match opcode {
            Opcode::FetchRootEnv => profile.mark_all_volatile_sensitive(),
            Opcode::FetchEnv(name) => {
                if name.as_ref() == "product" || name.as_ref() == "variant" {
                    profile.mark_all_volatile_sensitive();
                }
            }
            Opcode::FetchFast(path) => {
                if let Some(segments) = fast_path_segments(path) {
                    profile.mark_path(&segments);
                } else {
                    profile.mark_all_volatile_sensitive();
                }
            }
            // Dynamic member access can select any property. Treat all
            // volatile fields as read rather than guessing from nearby pushes.
            Opcode::Fetch => profile.mark_all_volatile_sensitive(),
            _ => {}
        }
    }
}

fn fast_path_segments(path: &[FetchFastTarget]) -> Option<Vec<String>> {
    let mut segments = Vec::new();
    let mut iter = path.iter();
    match iter.next() {
        Some(FetchFastTarget::Begin) => {}
        Some(FetchFastTarget::Root) => {
            if path.len() == 1 {
                return Some(Vec::new());
            }
        }
        _ => return None,
    }
    for target in iter {
        match target {
            FetchFastTarget::String(value) => segments.push(value.to_string()),
            FetchFastTarget::Number(index) => segments.push(index.to_string()),
            FetchFastTarget::Begin | FetchFastTarget::Root => return None,
        }
    }
    Some(segments)
}

/// A final pass-through expression (or direct input wiring) can copy volatile
/// input fields into the output even when no expression logically reads them.
/// Reusing such output would fabricate row evidence, so it is not shareable.
fn terminal_output_can_leak_input(
    node_kinds: &BTreeMap<String, String>,
    pass_through_nodes: &BTreeSet<String>,
    edges: &[Value],
) -> bool {
    let output_ids: Vec<&str> = node_kinds
        .iter()
        .filter_map(|(id, kind)| (kind == "outputNode").then_some(id.as_str()))
        .collect();
    if output_ids.is_empty() {
        return true;
    }

    for output_id in output_ids {
        let mut incoming = edges.iter().filter_map(|edge| {
            (edge.get("targetId").and_then(Value::as_str) == Some(output_id))
                .then(|| edge.get("sourceId").and_then(Value::as_str))
                .flatten()
        });
        let mut saw_incoming = false;
        for source in &mut incoming {
            saw_incoming = true;
            let Some(kind) = node_kinds.get(source) else {
                return true;
            };
            match kind.as_str() {
                "expressionNode" if !pass_through_nodes.contains(source) => {}
                "decisionTableNode" => {}
                _ => return true,
            }
        }
        if !saw_incoming {
            return true;
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn graph_with_expression(expression: &str) -> Value {
        json!({
            "nodes": [
                {"id":"in","type":"inputNode"},
                {"id":"expr","type":"expressionNode","content":{"expressions":[{"id":"e","key":"out","value":expression}]}},
                {"id":"out","type":"outputNode"}
            ],
            "edges": [
                {"sourceId":"in","targetId":"expr"},
                {"sourceId":"expr","targetId":"out"}
            ]
        })
    }

    fn graph_with_table_cells(input_test: &str, output_expression: &str) -> Value {
        json!({
            "nodes": [
                {"id":"in","type":"inputNode"},
                {"id":"tbl","type":"decisionTableNode","content":{
                    "hitPolicy":"first",
                    "inputs":[{"id":"i1","name":"amount","field":"loan.amount"}],
                    "outputs":[{"id":"o1","name":"reason","field":"reasons[]"}],
                    "rules":[{"_id":"r1","i1":input_test,"o1":output_expression}]
                }},
                {"id":"fin","type":"expressionNode","content":{"expressions":[
                    {"id":"e1","key":"eligible","value":"len(reasons ?? []) == 0"},
                    {"id":"e2","key":"reasons","value":"reasons ?? []"}
                ]}},
                {"id":"out","type":"outputNode"}
            ],
            "edges": [
                {"sourceId":"in","targetId":"tbl"},
                {"sourceId":"tbl","targetId":"fin"},
                {"sourceId":"fin","targetId":"out"}
            ]
        })
    }

    fn graph_with_table_output(output_expression: &str) -> Value {
        graph_with_table_cells("> 0", output_expression)
    }

    #[test]
    fn detects_exact_volatile_product_field_reads() {
        let profile = analyze_decision_jdm(&graph_with_expression(
            "product.code == 'FNMA30' and product.termMonths == 360",
        ));
        assert!(profile.shareable);
        assert!(profile.sensitive_product_fields.contains("code"));
        assert!(!profile.sensitive_product_fields.contains("termMonths"));
        assert!(!profile.variant_sensitive);
    }

    #[test]
    fn nonvolatile_product_reads_do_not_block_volatile_projection() {
        let profile = analyze_decision_jdm(&graph_with_expression(
            "product.termMonths == 360 and product.amortization == 'fixed'",
        ));
        assert!(profile.shareable);
        assert!(profile.sensitive_product_fields.is_empty());
    }

    #[test]
    fn variant_and_whole_product_reads_are_sensitive() {
        let profile = analyze_decision_jdm(&graph_with_expression(
            "len(keys(variant.programSet)) > 0 or product != null",
        ));
        assert!(profile.shareable);
        assert!(profile.variant_sensitive);
        for field in VOLATILE_PRODUCT_FIELDS {
            assert!(profile.sensitive_product_fields.contains(*field));
        }
    }

    #[test]
    fn string_literals_do_not_count_as_reads() {
        let profile = analyze_decision_jdm(&graph_with_expression(
            "'product.code variant' == 'product.code variant'",
        ));
        assert!(profile.shareable);
        assert!(profile.sensitive_product_fields.is_empty());
        assert!(!profile.variant_sensitive);
    }

    #[test]
    fn decision_table_output_provenance_strings_are_not_product_reads() {
        let profile = analyze_decision_jdm(&graph_with_table_output(
            "{id: 'x', message: 'product policy failed', source: 'product'}",
        ));
        assert!(profile.shareable);
        assert!(profile.sensitive_product_fields.is_empty());
        assert!(!profile.variant_sensitive);
    }

    #[test]
    fn decision_table_output_product_reads_remain_sensitive() {
        let profile = analyze_decision_jdm(&graph_with_table_output(
            "{id: 'x', message: product.code, source: 'product'}",
        ));
        assert!(profile.shareable);
        assert!(profile.sensitive_product_fields.contains("code"));
    }

    #[test]
    fn complete_boolean_input_cells_with_array_literals_remain_analyzable() {
        let profile = analyze_decision_jdm(&graph_with_table_cells(
            "(loan.amount in [100000, 200000]) and (true)",
            "{id: 'x', message: 'amount outside fixture set', source: 'base'}",
        ));
        assert!(profile.shareable);
        assert!(profile.sensitive_product_fields.is_empty());
        assert!(!profile.variant_sensitive);
    }

    #[test]
    fn dynamic_member_access_marks_every_volatile_field_sensitive() {
        let profile = analyze_decision_jdm(&graph_with_expression(
            "product[borrower.dynamicProductField] != null",
        ));
        assert!(profile.shareable);
        for field in VOLATILE_PRODUCT_FIELDS {
            assert!(profile.sensitive_product_fields.contains(*field));
        }
    }

    #[test]
    fn terminal_pass_through_is_not_shareable() {
        let mut graph = graph_with_expression("loan.amount");
        graph["nodes"][1]["content"]["passThrough"] = json!(true);
        let profile = analyze_decision_jdm(&graph);
        assert!(!profile.shareable);
    }

    #[test]
    fn unknown_nodes_are_not_shareable() {
        let mut graph = graph_with_expression("true");
        graph["nodes"][1]["type"] = json!("decisionNode");
        let profile = analyze_decision_jdm(&graph);
        assert!(!profile.shareable);
    }
}
