use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};

/// Row×column adjustment matrix spec — the stored authoring format. Each row
/// and column is a standard ZEN rule evaluated against the full loan context;
/// a populated cell's value applies when its row AND column rules are true.
/// Cells may overlap — all matches collect into `adjustments[]`.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct MatrixSpec {
    pub rows: Vec<MatrixAxis>,
    pub cols: Vec<MatrixAxis>,
    /// Sparse map `"<rowId>:<colId>"` -> scalar adjustment (number/bool/string).
    #[serde(default)]
    pub cells: Map<String, Value>,
    /// How downstream combines matches: sum (default) | list | min | max.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub op: Option<String>,
    /// Application order in the pricing waterfall — lower priority applies
    /// first (range 1–1000, default 100). Pipeline-level metadata: the
    /// compiled JDM is unchanged because ordering is orthogonal to
    /// per-matrix evaluation.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub priority: Option<i32>,
    /// Exclusion group for overlay suppression (e.g. `"ficoLtv"`,
    /// `"highBalance"`). While a program suppressing the group is active the
    /// matrix contributes 0 and is marked `suppressed` in the waterfall.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub exclusion_group: Option<String>,
    /// Economic meaning of the aggregated matrix value. Omitted means the
    /// legacy semantics: a signed price adjustment measured in price points.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub component: Option<MatrixComponent>,
    /// Post-aggregation min/max clamp in the component's declared unit.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cap: Option<MatrixCap>,
    /// Post-cap rounding in the component's declared unit.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rounding: Option<MatrixRounding>,
    /// Descriptive source/provenance metadata. Never interpreted by the
    /// pricing engine; carried with the immutable artifact so agency grids
    /// remain traceable to their authoritative publication.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub metadata: Option<Value>,
    /// Cheap structured activation gate. When a declared dimension
    /// (`agencies`, `investors`, `purposes`, `amortization`, or `loanTypes`) does not match
    /// the priced product/loan, the matrix is waterfall-inactive without
    /// entering the engine — scaling the warm path with the matrices that can
    /// actually apply rather than the whole catalog.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub activation: Option<Value>,
}

/// Economic classification for a matrix artifact. The numeric cell values are
/// magnitudes for non-price components; `type` determines whether they are a
/// cost or credit. Legacy signed price adjustments remain signed price points.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct MatrixComponent {
    /// priceAdjustment | fee | credit | mortgageInsurance | fundingFee |
    /// guaranteeFee | buydownSubsidy | otherCost.
    #[serde(rename = "type")]
    pub component_type: String,
    /// pricePoints | fixedDollar | percentOfLoanAmount |
    /// annualPercentOfLoanAmount | monthlyPercentOfLoanAmount.
    pub unit: String,
    /// price | upfront | financed | recurring.
    pub timing: String,
    /// borrower | lender | seller | investor | other. Required for non-price
    /// components so cost attribution is explicit.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub payer: Option<String>,
    /// monthly | annual | other; required for recurring fixed-dollar amounts.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub recurrence: Option<String>,
    /// Dollar-conversion basis for loan-percent units: omitted/`loanAmount`
    /// uses canonical `loan.amount`; `baseLoanAmount` uses explicit
    /// `loan.baseAmount` (for example agency fees calculated before financing
    /// the fee itself).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub basis: Option<String>,
    /// Buydown/payment boundary. `upstreamCalculator` means MPEx returns the
    /// subsidy economics and an upstream payment calculator owns payment
    /// scheduling; the matrix never represents the buydown as a note-rate change.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub payment_effect: Option<String>,
}

impl MatrixComponent {
    pub fn legacy_price_adjustment() -> Self {
        Self {
            component_type: "priceAdjustment".into(),
            unit: "pricePoints".into(),
            timing: "price".into(),
            payer: None,
            recurrence: None,
            basis: None,
            payment_effect: None,
        }
    }

    pub fn is_price_adjustment(&self) -> bool {
        self.component_type == "priceAdjustment"
            && self.unit == "pricePoints"
            && self.timing == "price"
    }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct MatrixCap {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub min: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max: Option<f64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct MatrixRounding {
    /// Positive increment in the component's declared unit.
    pub increment: f64,
    /// nearest | up | down. `nearest` breaks ties away from zero.
    pub mode: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct MatrixAxis {
    pub id: String,
    #[serde(default)]
    pub label: Option<String>,
    /// Standard ZEN expression evaluated in the full context, e.g.
    /// `loan.ltv > 80 && loan.ltv <= 90`.
    pub expr: String,
}

/// One spec cell exploded for evaluation/debug output.
pub struct MatrixCell<'a> {
    pub row_id: &'a str,
    pub col_id: &'a str,
    pub row_expr: &'a str,
    pub col_expr: &'a str,
    pub value: &'a Value,
}

const OPS: [&str; 4] = ["sum", "list", "min", "max"];
const COMPONENT_TYPES: [&str; 8] = [
    "priceAdjustment",
    "fee",
    "credit",
    "mortgageInsurance",
    "fundingFee",
    "guaranteeFee",
    "buydownSubsidy",
    "otherCost",
];
const COMPONENT_UNITS: [&str; 5] = [
    "pricePoints",
    "fixedDollar",
    "percentOfLoanAmount",
    "annualPercentOfLoanAmount",
    "monthlyPercentOfLoanAmount",
];
const COMPONENT_TIMINGS: [&str; 4] = ["price", "upfront", "financed", "recurring"];
const COMPONENT_PAYERS: [&str; 5] = ["borrower", "lender", "seller", "investor", "other"];
const COMPONENT_RECURRENCES: [&str; 3] = ["monthly", "annual", "other"];
const COMPONENT_BASES: [&str; 2] = ["loanAmount", "baseLoanAmount"];
const PAYMENT_EFFECTS: [&str; 2] = ["none", "upstreamCalculator"];
const ROUNDING_MODES: [&str; 3] = ["nearest", "up", "down"];

impl MatrixSpec {
    /// Parses and validates a spec: ids are unique and colon-free, row/col
    /// expressions compile as standard ZEN, every cell references a known
    /// row:col pair and carries a scalar value, `op` is a known aggregator.
    pub fn parse(spec: &Value) -> Result<Self, String> {
        let parsed: Self = serde_json::from_value(spec.clone())
            .map_err(|e| format!("invalid matrix spec: {e}"))?;
        parsed.validate()?;
        Ok(parsed)
    }

    fn validate(&self) -> Result<(), String> {
        if let Some(metadata) = &self.metadata {
            if !metadata.is_object() {
                return Err("metadata must be an object when present".into());
            }
        }
        let op = self.op();
        if !OPS.contains(&op.as_str()) {
            return Err(format!("op must be one of {OPS:?}, got {op:?}"));
        }
        if let Some(priority) = self.priority {
            if !(1..=1000).contains(&priority) {
                return Err(format!("priority must be in 1..=1000, got {priority}"));
            }
        }
        if let Some(group) = &self.exclusion_group {
            // camelCase: lowercase alpha lead, alphanumerics only — the same
            // shape programs use for suppression handles, so matrix groups
            // and program declarations match exactly.
            let valid = !group.is_empty()
                && group.chars().next().is_some_and(|c| c.is_ascii_lowercase())
                && group.chars().all(|c| c.is_ascii_alphanumeric());
            if !valid {
                return Err(format!(
                    "exclusionGroup must be camelCase alphanumeric (e.g. \"ficoLtv\"), got {group:?}"
                ));
            }
        }
        if let Some(component) = &self.component {
            if !COMPONENT_TYPES.contains(&component.component_type.as_str()) {
                return Err(format!(
                    "component.type must be one of {COMPONENT_TYPES:?}, got {:?}",
                    component.component_type
                ));
            }
            if !COMPONENT_UNITS.contains(&component.unit.as_str()) {
                return Err(format!(
                    "component.unit must be one of {COMPONENT_UNITS:?}, got {:?}",
                    component.unit
                ));
            }
            if !COMPONENT_TIMINGS.contains(&component.timing.as_str()) {
                return Err(format!(
                    "component.timing must be one of {COMPONENT_TIMINGS:?}, got {:?}",
                    component.timing
                ));
            }
            if component.is_price_adjustment() {
                if component.payer.is_some()
                    || component.recurrence.is_some()
                    || component.basis.is_some()
                    || component.payment_effect.is_some()
                {
                    return Err(
                        "priceAdjustment components may not declare payer, recurrence, basis, or paymentEffect"
                            .into(),
                    );
                }
            } else {
                if component.unit == "pricePoints" || component.timing == "price" {
                    return Err(
                        "non-price components may not use pricePoints/price timing; use fixedDollar or loan-percent units with upfront, financed, or recurring timing"
                            .into(),
                    );
                }
                let Some(payer) = &component.payer else {
                    return Err("non-price components must declare component.payer".into());
                };
                if !COMPONENT_PAYERS.contains(&payer.as_str()) {
                    return Err(format!(
                        "component.payer must be one of {COMPONENT_PAYERS:?}, got {payer:?}"
                    ));
                }
                for value in self.cells.values() {
                    let Some(amount) = value.as_f64() else {
                        return Err("non-price component cells must be numeric magnitudes".into());
                    };
                    if amount < 0.0 {
                        return Err(
                            "non-price component cells must be non-negative magnitudes; use suppression for waivers"
                                .into(),
                        );
                    }
                }
            }
            if let Some(basis) = &component.basis {
                if !COMPONENT_BASES.contains(&basis.as_str()) {
                    return Err(format!(
                        "component.basis must be one of {COMPONENT_BASES:?}, got {basis:?}"
                    ));
                }
                if !matches!(
                    component.unit.as_str(),
                    "percentOfLoanAmount"
                        | "annualPercentOfLoanAmount"
                        | "monthlyPercentOfLoanAmount"
                ) {
                    return Err("component.basis is only meaningful for loan-percent units".into());
                }
            }
            if let Some(recurrence) = &component.recurrence {
                if !COMPONENT_RECURRENCES.contains(&recurrence.as_str()) {
                    return Err(format!(
                        "component.recurrence must be one of {COMPONENT_RECURRENCES:?}, got {recurrence:?}"
                    ));
                }
                if component.timing != "recurring" {
                    return Err("component.recurrence requires timing 'recurring'".into());
                }
            }
            if component.timing == "recurring" {
                match component.unit.as_str() {
                    "annualPercentOfLoanAmount" | "monthlyPercentOfLoanAmount" => {}
                    "fixedDollar" if component.recurrence.is_some() => {}
                    other => {
                        return Err(format!(
                            "recurring components require annual/monthly loan-percent units or fixedDollar with recurrence, got {other:?}"
                        ))
                    }
                }
            } else if matches!(
                component.unit.as_str(),
                "annualPercentOfLoanAmount" | "monthlyPercentOfLoanAmount"
            ) {
                return Err("annual/monthly loan-percent units require timing 'recurring'".into());
            }
            if let Some(effect) = &component.payment_effect {
                if !PAYMENT_EFFECTS.contains(&effect.as_str()) {
                    return Err(format!(
                        "component.paymentEffect must be one of {PAYMENT_EFFECTS:?}, got {effect:?}"
                    ));
                }
                if component.component_type != "buydownSubsidy" {
                    return Err(
                        "component.paymentEffect is only meaningful for buydownSubsidy components"
                            .into(),
                    );
                }
            } else if component.component_type == "buydownSubsidy" {
                return Err(
                    "buydownSubsidy components must declare paymentEffect so payment effects are explicit"
                        .into(),
                );
            }
        }
        if let Some(cap) = self.cap {
            if cap.min.is_none() && cap.max.is_none() {
                return Err("cap must declare min and/or max".into());
            }
            if let (Some(min), Some(max)) = (cap.min, cap.max) {
                if min > max {
                    return Err(format!("cap.min {min} must be <= cap.max {max}"));
                }
            }
        }
        if let Some(rounding) = &self.rounding {
            if rounding.increment <= 0.0 {
                return Err(format!(
                    "rounding.increment must be positive, got {}",
                    rounding.increment
                ));
            }
            if !ROUNDING_MODES.contains(&rounding.mode.as_str()) {
                return Err(format!(
                    "rounding.mode must be one of {ROUNDING_MODES:?}, got {:?}",
                    rounding.mode
                ));
            }
        }
        for axis in self.rows.iter().chain(self.cols.iter()) {
            if axis.id.is_empty() || axis.id.contains(':') {
                return Err(format!(
                    "axis id must be non-empty and colon-free: {:?}",
                    axis.id
                ));
            }
            zen_expression::compile_expression(&axis.expr)
                .map_err(|e| format!("axis {:?} expression invalid: {e}", axis.id))?;
        }
        for (dup, kind) in [
            (has_dup(self.rows.iter().map(|r| r.id.as_str())), "row"),
            (has_dup(self.cols.iter().map(|c| c.id.as_str())), "col"),
        ] {
            if let Some(id) = dup {
                return Err(format!("duplicate {kind} id {id:?}"));
            }
        }
        for (cell_key, value) in &self.cells {
            let (row_id, col_id) = split_cell_key(cell_key)?;
            if !self.rows.iter().any(|r| r.id == row_id) {
                return Err(format!(
                    "cell {cell_key:?} references unknown row {row_id:?}"
                ));
            }
            if !self.cols.iter().any(|c| c.id == col_id) {
                return Err(format!(
                    "cell {cell_key:?} references unknown col {col_id:?}"
                ));
            }
            match value {
                Value::Number(_) | Value::Bool(_) | Value::String(_) => {}
                _ => {
                    return Err(format!(
                        "cell {cell_key:?} value must be a scalar (number/bool/string)"
                    ))
                }
            }
        }
        Ok(())
    }

    pub fn op(&self) -> String {
        self.op.clone().unwrap_or_else(|| "sum".into())
    }

    /// Waterfall application order — lower applies first (default 100).
    pub fn priority(&self) -> i32 {
        self.priority.unwrap_or(100)
    }

    /// Populated cells in deterministic (sorted) order.
    pub fn cells(&self) -> Vec<MatrixCell<'_>> {
        let mut keys: Vec<&String> = self.cells.keys().collect();
        keys.sort();
        keys.into_iter()
            .filter_map(|key| {
                let (row_id, col_id) = key.split_once(':')?;
                Some(MatrixCell {
                    row_id,
                    col_id,
                    row_expr: &self.rows.iter().find(|r| r.id == row_id)?.expr,
                    col_expr: &self.cols.iter().find(|c| c.id == col_id)?.expr,
                    value: self.cells.get(key)?,
                })
            })
            .collect()
    }

    /// Compiles the spec to a JDM decision graph.
    ///
    /// Each populated cell becomes one decision-table rule whose input cell is
    /// the standard expression `(<rowExpr>) and (<colExpr>)` — the input column
    /// carries no `field`, so cells evaluate against the whole context rather
    /// than as unary tests on one input. `hitPolicy: "first"` combined with the
    /// `adjustments[]` collect column gathers every matching cell (a plain
    /// `collect` policy emits an array that would replace the downstream
    /// context object). A final expression node applies `op` to `adjustments`.
    pub fn to_jdm(&self) -> Result<Value, String> {
        let op = self.op();
        let mut rules = Vec::new();
        for cell in self.cells() {
            rules.push(json!({
                "_id": format!("{}:{}", cell.row_id, cell.col_id),
                "i1": format!("({}) and ({})", cell.row_expr, cell.col_expr),
                // serde_json::to_string on a scalar Value cannot fail.
                "o1": serde_json::to_string(cell.value).unwrap_or_default(),
            }));
        }

        let aggregate = match op.as_str() {
            "list" => "adjustments ?? []".to_string(),
            // sum/min/max over the collected matches; empty -> null for
            // min/max, 0 for sum.
            other => format!("{other}(adjustments ?? [])"),
        };

        let jdm = json!({
            "nodes": [
                {"id": "in", "type": "inputNode", "name": "Request"},
                {"id": "mtx", "type": "decisionTableNode", "name": "Matrix",
                 "content": {
                    "hitPolicy": "first",
                    "inputs": [{"id": "i1", "name": "cell", "field": ""}],
                    "outputs": [{"id": "o1", "name": "adjustment", "field": "adjustments[]"}],
                    "rules": rules,
                 }},
                {"id": "agg", "type": "expressionNode", "name": "Aggregate",
                 "content": {"expressions": [
                    {"id": "e1", "key": "adjustments", "value": "adjustments ?? []"},
                    {"id": "e2", "key": "value", "value": aggregate},
                    {"id": "e3", "key": "op", "value": format!("'{op}'")},
                 ]}},
                {"id": "out", "type": "outputNode", "name": "Response"},
            ],
            "edges": [
                {"id": "e1", "sourceId": "in", "targetId": "mtx"},
                {"id": "e2", "sourceId": "mtx", "targetId": "agg"},
                {"id": "e3", "sourceId": "agg", "targetId": "out"},
            ],
        });
        // Prove the compiled graph parses as engine input before it ever
        // reaches a draft row.
        serde_json::from_value::<zen_engine::model::DecisionContent>(jdm.clone())
            .map_err(|e| format!("compiled JDM failed validation: {e}"))?;
        Ok(jdm)
    }
}

/// Per-cell debug detail from a simulation: which half of the rule matched.
#[derive(Debug, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CellMatch {
    pub row: String,
    pub col: String,
    pub row_matched: bool,
    pub col_matched: bool,
    pub matched: bool,
    pub value: Value,
}

#[derive(Debug, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SimulateResult {
    /// The compiled decision's result: `{adjustments, value, op}`.
    pub result: Value,
    pub cells: Vec<CellMatch>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub performance: Option<String>,
}

/// Compiles `spec` and evaluates it against `context` directly (editor preview
/// — no publication needed). zen `Variable` is `Rc`-based/`!Send`, so the eval
/// runs on a blocking thread with its own current-thread runtime, same as the
/// eligibility path.
pub async fn simulate(spec_json: &Value, context: &Value) -> Result<SimulateResult, String> {
    let spec = MatrixSpec::parse(spec_json)?;
    let jdm = spec.to_jdm()?;
    let context = context.clone();
    let spec_cells: Vec<(String, String, String, String, Value)> = spec
        .cells()
        .into_iter()
        .map(|c| {
            (
                c.row_id.to_string(),
                c.col_id.to_string(),
                c.row_expr.to_string(),
                c.col_expr.to_string(),
                c.value.clone(),
            )
        })
        .collect();

    tokio::task::spawn_blocking(move || {
        use zen_engine::loader::MemoryLoader;
        use zen_engine::model::DecisionContent;
        use zen_engine::{DecisionEngine, Variable};

        let content: DecisionContent = serde_json::from_value(jdm)
            .map_err(|e| format!("compiled JDM failed validation: {e}"))?;
        let loader = MemoryLoader::default();
        loader.add("matrix.simulate", content);
        let engine = DecisionEngine::default().with_loader(std::sync::Arc::new(loader));

        let ctx_var: Variable = context.clone().into();
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .map_err(|e| e.to_string())?;
        let eval =
            rt.block_on(engine.evaluate_serialized("matrix.simulate", ctx_var, Default::default()));
        let eval = eval.map_err(|e| format!("matrix evaluation failed: {e}"))?;

        // Per-cell detail: evaluate each axis rule separately so the editor can
        // show exactly which side of a cell failed.
        let cells = spec_cells
            .iter()
            .map(|(row_id, col_id, row_expr, col_expr, value)| {
                let eval_axis = |expr: &str| {
                    zen_expression::evaluate_expression(expr, context.clone().into())
                        .ok()
                        .and_then(|v| serde_json::to_value(v).ok())
                        .and_then(|v| v.as_bool())
                        .unwrap_or(false)
                };
                let (row_matched, col_matched) = (eval_axis(row_expr), eval_axis(col_expr));
                CellMatch {
                    row: row_id.clone(),
                    col: col_id.clone(),
                    row_matched,
                    col_matched,
                    matched: row_matched && col_matched,
                    value: value.clone(),
                }
            })
            .collect();

        Ok(SimulateResult {
            result: eval.get("result").cloned().unwrap_or(Value::Null),
            cells,
            performance: eval
                .get("performance")
                .and_then(Value::as_str)
                .map(str::to_string),
        })
    })
    .await
    .map_err(|e| format!("simulate task failed: {e}"))?
}

fn split_cell_key(key: &str) -> Result<(&str, &str), String> {
    key.split_once(':')
        .filter(|(r, c)| !r.is_empty() && !c.is_empty())
        .ok_or_else(|| format!("cell key must be \"<rowId>:<colId>\", got {key:?}"))
}

fn has_dup<'a>(mut ids: impl Iterator<Item = &'a str>) -> Option<String> {
    let mut seen = std::collections::HashSet::new();
    ids.find(|id| !seen.insert(*id)).map(str::to_string)
}
