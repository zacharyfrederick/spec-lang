//! Zero-dependency static BFS model checker for finite `system` state spaces (`specc verify`).

use std::collections::{HashMap, HashSet, VecDeque};

use crate::ast::*;
use crate::lexer::{Token, TokenKind, tokenize};
use crate::loader::{LoadedPackage, canonical_module_key};

const MAX_EXPLORED_STATES: usize = 100_000;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TraceStep {
    pub field: String,
    pub event: String,
    pub next_state: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Counterexample {
    pub system: String,
    pub invariant: String,
    pub initial: Vec<(String, String)>,
    pub trace: Vec<TraceStep>,
    pub reached: Vec<(String, String)>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SystemVerification {
    pub system: String,
    pub states_explored: usize,
    pub counterexample: Option<Counterexample>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SkippedSystem {
    pub system: String,
    pub reason: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VerifyReport {
    pub deadlocks: Vec<String>,
    pub systems: Vec<SystemVerification>,
    pub skipped_systems: Vec<SkippedSystem>,
    pub warnings: Vec<String>,
}

impl VerifyReport {
    pub fn has_failures(&self) -> bool {
        !self.deadlocks.is_empty() || self.systems.iter().any(|s| s.counterexample.is_some())
    }
}

pub fn verify_package(pkg: &LoadedPackage) -> VerifyReport {
    let mut deadlocks = Vec::new();
    let mut systems = Vec::new();
    let mut skipped_systems = Vec::new();
    let mut warnings = Vec::new();

    // Index in-scope enums for root file
    let mut enum_map: HashMap<&str, &EnumDef> = HashMap::new();
    for item in &pkg.root.items {
        if let Item::Use(u) = item {
            let key = canonical_module_key(&u.module_path);
            if let Some(dep) = pkg.modules.get(&key) {
                for name in &u.items {
                    for dep_item in &dep.items {
                        if let Item::Enum(e) = dep_item
                            && &e.name == name
                        {
                            enum_map.insert(e.name.as_str(), e);
                        }
                    }
                }
            }
        }
    }
    for item in &pkg.root.items {
        if let Item::Enum(e) = item {
            enum_map.insert(e.name.as_str(), e);
            for v in &e.variants {
                if !v.terminal && v.transitions.is_empty() {
                    deadlocks.push(format!(
                        "Deadlock state '{}::{}' has no outgoing transitions and is not marked terminal (-> !)",
                        e.name, v.name
                    ));
                }
            }
        }
    }

    let mut inv_by_system: HashMap<&str, Vec<&str>> = HashMap::new();
    for item in &pkg.root.items {
        if let Item::Invariant(inv) = item {
            for clause in &inv.clauses {
                if let InvariantClause::Global { expr, .. } = clause {
                    inv_by_system
                        .entry(inv.target.as_str())
                        .or_default()
                        .push(expr.as_str());
                }
            }
        }
    }

    for item in &pkg.root.items {
        if let Item::System(sys) = item {
            let invs = inv_by_system
                .get(sys.name.as_str())
                .map(|v| v.as_slice())
                .unwrap_or(&[]);
            match verify_system(sys, invs, &enum_map, &mut warnings) {
                Ok(res) => systems.push(res),
                Err(reason) => skipped_systems.push(SkippedSystem {
                    system: sys.name.clone(),
                    reason,
                }),
            }
        }
    }

    VerifyReport {
        deadlocks,
        systems,
        skipped_systems,
        warnings,
    }
}

fn verify_system(
    sys: &SystemDef,
    invariants: &[&str],
    enum_map: &HashMap<&str, &EnumDef>,
    warnings: &mut Vec<String>,
) -> Result<SystemVerification, String> {
    // Collect enum-typed fields in this system that have a known initial state (or first variant)
    let mut machines: Vec<(&str, &EnumDef, usize)> = Vec::new();
    for f in &sys.fields {
        let base_ty = f.ty.split('<').next().unwrap_or(&f.ty);
        if let Some(&en) = enum_map.get(base_ty) {
            let Some(init_idx) = (if let Some(init_name) = &f.initial {
                en.variants.iter().position(|v| &v.name == init_name)
            } else {
                Some(0)
            }) else {
                return Err(format!("unknown initial state for field '{}'", f.name));
            };
            machines.push((f.name.as_str(), en, init_idx));
        }
    }

    // Only model-check systems that have at least one enum machine AND at least one boolean invariant
    // expressible over enum states (skipping collection-only invariants like `forall`/`sum`/`count`).
    let state_invs: Vec<&str> = invariants
        .iter()
        .copied()
        .filter(|expr| {
            !expr.contains("forall ") && !expr.contains("sum(") && !expr.contains("count(")
        })
        .collect();
    if machines.is_empty() {
        return Err("no enum state-machine fields".to_string());
    }
    if state_invs.is_empty() {
        return Err(if invariants.is_empty() {
            "no invariants declared".to_string()
        } else {
            "only collection invariants (forall/sum/count); no state-level enum invariants"
                .to_string()
        });
    }

    // Warn on unwired enum fields inside systems that use `atomic` coordination:
    // fields referenced by no `atomic` step, no `require`, and no state invariant silently
    // multiply the BFS state space without contributing to verification.
    let atomic_fields: HashSet<&str> = sys
        .atomics
        .iter()
        .flat_map(|a| a.steps.iter().map(|s| s.field.as_str()))
        .collect();
    if !sys.atomics.is_empty() {
        let mut referenced: HashSet<&str> = atomic_fields.clone();
        for atomic in &sys.atomics {
            for req in &atomic.requires {
                collect_ident_refs(&req.expr, &machines, &mut referenced);
            }
        }
        for inv_expr in &state_invs {
            collect_ident_refs(inv_expr, &machines, &mut referenced);
        }
        for (fname, en, _) in &machines {
            if !referenced.contains(*fname) {
                warnings.push(format!(
                    "system `{}` has unwired enum field `{}: {}` (referenced by no atomic or state invariant; multiplies BFS state space)",
                    sys.name, fname, en.name
                ));
            }
        }
    }

    let mut blocked_wildcards: HashSet<(String, String, String, String, String)> = HashSet::new();

    let initial_vec: Vec<usize> = machines.iter().map(|(_, _, idx)| *idx).collect();
    let format_state = |vec: &[usize]| -> Vec<(String, String)> {
        machines
            .iter()
            .zip(vec.iter())
            .map(|((fname, en, _), &idx)| (fname.to_string(), en.variants[idx].name.clone()))
            .collect()
    };

    let mut visited: HashSet<Vec<usize>> = HashSet::new();
    let mut queue: VecDeque<(Vec<usize>, Vec<TraceStep>)> = VecDeque::new();
    visited.insert(initial_vec.clone());
    queue.push_back((initial_vec.clone(), Vec::new()));

    let mut explored = 0usize;

    while let Some((curr, trace)) = queue.pop_front() {
        explored += 1;

        // Build field -> current variant name map
        let mut env: HashMap<&str, &str> = HashMap::new();
        for ((fname, en, _), &idx) in machines.iter().zip(curr.iter()) {
            env.insert(*fname, en.variants[idx].name.as_str());
        }

        // Check every state invariant at this reachable state
        for &inv_expr in &state_invs {
            if let Some(false) = eval_bool_invariant(inv_expr, &env) {
                return Ok(SystemVerification {
                    system: sys.name.clone(),
                    states_explored: explored,
                    counterexample: Some(Counterexample {
                        system: sys.name.clone(),
                        invariant: inv_expr.to_string(),
                        initial: format_state(&initial_vec),
                        trace,
                        reached: format_state(&curr),
                    }),
                });
            }
        }

        if explored >= MAX_EXPLORED_STATES {
            break;
        }

        // Expand legal transitions:
        // - If `atomic` actions are declared on this system, machines participating in any `atomic`
        //   only move via those coordinated `atomic` actions; non-participating machines move freely.
        for atomic in &sys.atomics {
            let requires_ok = atomic
                .requires
                .iter()
                .all(|r| eval_bool_invariant(&r.expr, &env) == Some(true));
            if !requires_ok {
                continue;
            }
            let mut non_wildcards_ok = true;
            for step in &atomic.steps {
                if step.is_wildcard() {
                    continue;
                }
                let Some(m_idx) = machines
                    .iter()
                    .position(|(fname, _, _)| *fname == step.field)
                else {
                    non_wildcards_ok = false;
                    break;
                };
                let (_, en, _) = machines[m_idx];
                if en.variants[curr[m_idx]].name != step.from {
                    non_wildcards_ok = false;
                    break;
                }
            }
            let mut matches_all = true;
            let mut next = curr.clone();
            for step in &atomic.steps {
                let Some(m_idx) = machines
                    .iter()
                    .position(|(fname, _, _)| *fname == step.field)
                else {
                    matches_all = false;
                    break;
                };
                let (_, en, _) = machines[m_idx];
                let curr_v = &en.variants[curr[m_idx]];
                let Some(to_idx) = en.variants.iter().position(|x| x.name == step.to) else {
                    matches_all = false;
                    break;
                };
                if step.is_wildcard() {
                    let has_edge = curr_v
                        .transitions
                        .iter()
                        .any(|t| t.target == step.to && t.event == step.event);
                    if !has_edge && curr_v.name != step.to {
                        if atomic.steps.len() > 1 && non_wildcards_ok && !curr_v.terminal {
                            let key = (
                                atomic.name.clone(),
                                step.field.clone(),
                                curr_v.name.clone(),
                                step.to.clone(),
                                step.event.clone(),
                            );
                            if blocked_wildcards.insert(key) {
                                warnings.push(format!(
                                    "system `{}` atomic `{}` wildcard step `{}: * -> {} on {}` is blocked from reachable state `{}` (no matching transition)",
                                    sys.name, atomic.name, step.field, step.to, step.event, curr_v.name
                                ));
                            }
                        }
                        matches_all = false;
                        break;
                    }
                } else if curr_v.name != step.from {
                    matches_all = false;
                    break;
                }
                next[m_idx] = to_idx;
            }
            if matches_all && visited.insert(next.clone()) {
                let mut next_trace = trace.clone();
                next_trace.push(TraceStep {
                    field: sys.name.clone(),
                    event: format!("atomic::{}", atomic.name),
                    next_state: atomic
                        .steps
                        .iter()
                        .map(|s| format!("{}={}", s.field, s.to))
                        .collect::<Vec<_>>()
                        .join(", "),
                });
                queue.push_back((next, next_trace));
            }
        }

        for (m_idx, (fname, en, _)) in machines.iter().enumerate() {
            if atomic_fields.contains(*fname) {
                continue;
            }
            let v = &en.variants[curr[m_idx]];
            for t in &v.transitions {
                if let Some(next_v_idx) = en.variants.iter().position(|x| x.name == t.target) {
                    let mut next = curr.clone();
                    next[m_idx] = next_v_idx;
                    if visited.insert(next.clone()) {
                        let mut next_trace = trace.clone();
                        next_trace.push(TraceStep {
                            field: fname.to_string(),
                            event: t.event.clone(),
                            next_state: t.target.clone(),
                        });
                        queue.push_back((next, next_trace));
                    }
                }
            }
        }
    }

    Ok(SystemVerification {
        system: sys.name.clone(),
        states_explored: explored,
        counterexample: None,
    })
}

fn collect_ident_refs<'a>(
    expr: &str,
    machines: &[(&'a str, &EnumDef, usize)],
    out: &mut HashSet<&'a str>,
) {
    if let Ok(tokens) = tokenize(expr) {
        for tok in tokens {
            if let TokenKind::Ident(id) = tok.kind
                && let Some((fname, _, _)) = machines.iter().find(|(f, _, _)| *f == id.as_str())
            {
                out.insert(*fname);
            }
        }
    }
}

/// Evaluates boolean invariants over enum states (`!`, `&&`, `||`, `==`, `!=`, `is`, parentheses).
fn eval_bool_invariant(expr: &str, env: &HashMap<&str, &str>) -> Option<bool> {
    let tokens = tokenize(expr).ok()?;
    let mut eval = BoolEval {
        tokens,
        pos: 0,
        env,
    };
    let res = eval.parse_or()?;
    if matches!(eval.peek().kind, TokenKind::Eof) {
        Some(res)
    } else {
        None
    }
}

struct BoolEval<'a> {
    tokens: Vec<Token>,
    pos: usize,
    env: &'a HashMap<&'a str, &'a str>,
}

impl<'a> BoolEval<'a> {
    fn peek(&self) -> &Token {
        &self.tokens[self.pos]
    }

    fn bump(&mut self) -> Token {
        let t = self.tokens[self.pos].clone();
        if self.pos + 1 < self.tokens.len() {
            self.pos += 1;
        }
        t
    }

    fn parse_or(&mut self) -> Option<bool> {
        let mut lhs = self.parse_and()?;
        while self.peek().kind == TokenKind::OrOr {
            self.bump();
            let rhs = self.parse_and()?;
            lhs = lhs || rhs;
        }
        Some(lhs)
    }

    fn parse_and(&mut self) -> Option<bool> {
        let mut lhs = self.parse_unary()?;
        while self.peek().kind == TokenKind::AndAnd {
            self.bump();
            let rhs = self.parse_unary()?;
            lhs = lhs && rhs;
        }
        Some(lhs)
    }

    fn parse_unary(&mut self) -> Option<bool> {
        if self.peek().kind == TokenKind::Bang {
            self.bump();
            return Some(!self.parse_unary()?);
        }
        if self.peek().kind == TokenKind::LParen {
            self.bump();
            let inner = self.parse_or()?;
            if self.peek().kind != TokenKind::RParen {
                return None;
            }
            self.bump();
            return Some(inner);
        }
        self.parse_atom()
    }

    fn parse_atom(&mut self) -> Option<bool> {
        let tok = self.bump();
        let TokenKind::Ident(lhs) = tok.kind else {
            return None;
        };
        if lhs == "true" {
            return Some(true);
        }
        if lhs == "false" {
            return Some(false);
        }
        let current = *self.env.get(lhs.as_str())?;
        match &self.peek().kind {
            TokenKind::EqEq => {
                self.bump();
                let TokenKind::Ident(rhs) = self.bump().kind else {
                    return None;
                };
                Some(current == rhs)
            }
            TokenKind::BangEq => {
                self.bump();
                let TokenKind::Ident(rhs) = self.bump().kind else {
                    return None;
                };
                Some(current != rhs)
            }
            TokenKind::Ident(kw) if kw == "is" => {
                self.bump();
                let TokenKind::Ident(rhs) = self.bump().kind else {
                    return None;
                };
                Some(current == rhs)
            }
            _ => None,
        }
    }
}
