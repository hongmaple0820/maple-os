use std::collections::{HashMap, HashSet};

/// Hard ceiling for collaboration task DAG depth.
pub const MAX_ALLOWED_DEPTH: u32 = 3;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum VisitState {
    Unvisited,
    Visiting,
    Visited,
}

/// Detects whether any cycle exists in a task dependency graph `(node_id, deps)`.
///
/// Uses deterministic 3-color DFS so diamond DAGs pass while self-loops and
/// multi-hop dependency cycles return `true`.
pub fn detect_cycle(nodes: &[(String, Vec<String>)]) -> bool {
    let adj: HashMap<&str, &[String]> = nodes
        .iter()
        .map(|(id, deps)| (id.as_str(), deps.as_slice()))
        .collect();
    let mut state: HashMap<&str, VisitState> = nodes
        .iter()
        .map(|(id, _)| (id.as_str(), VisitState::Unvisited))
        .collect();

    fn dfs<'a>(
        node: &'a str,
        adj: &HashMap<&'a str, &'a [String]>,
        state: &mut HashMap<&'a str, VisitState>,
    ) -> bool {
        match state.get(node).copied() {
            Some(VisitState::Visiting) => return true,
            Some(VisitState::Visited) | None => return false,
            Some(VisitState::Unvisited) => {}
        }
        state.insert(node, VisitState::Visiting);
        if let Some(deps) = adj.get(node) {
            for dep in *deps {
                if dfs(dep.as_str(), adj, state) {
                    return true;
                }
            }
        }
        state.insert(node, VisitState::Visited);
        false
    }

    for (id, _) in nodes {
        if state.get(id.as_str()) == Some(&VisitState::Unvisited)
            && dfs(id.as_str(), &adj, &mut state)
        {
            return true;
        }
    }
    false
}

/// Validates existence of all dependencies/parents, checks for DAG cycles,
/// and computes the topological depth of every node.
///
/// Each item in `nodes` is `(id, parent_task_id, deps)`.
pub fn validate_dag_and_depths(
    nodes: &[(String, Option<String>, Vec<String>)],
    max_depth: u32,
) -> Result<HashMap<String, u32>, String> {
    let known: HashSet<&str> = nodes.iter().map(|(id, _, _)| id.as_str()).collect();
    let mut edges: Vec<(String, Vec<String>)> = Vec::with_capacity(nodes.len());

    for (id, parent, deps) in nodes {
        let mut combined = Vec::with_capacity(deps.len() + usize::from(parent.is_some()));
        if let Some(pid) = parent {
            if !known.contains(pid.as_str()) {
                return Err(format!("MISSING_DEPENDENCY: parent task {pid}"));
            }
            combined.push(pid.clone());
        }
        for dep in deps {
            if !known.contains(dep.as_str()) {
                return Err(format!("MISSING_DEPENDENCY: {dep}"));
            }
            combined.push(dep.clone());
        }
        edges.push((id.clone(), combined));
    }

    if detect_cycle(&edges) {
        return Err("DAG_CYCLE_DETECTED".to_string());
    }

    let edge_map: HashMap<&str, &[String]> = edges
        .iter()
        .map(|(id, deps)| (id.as_str(), deps.as_slice()))
        .collect();
    let mut memo: HashMap<String, u32> = HashMap::with_capacity(nodes.len());

    fn compute_depth(
        node: &str,
        edge_map: &HashMap<&str, &[String]>,
        memo: &mut HashMap<String, u32>,
    ) -> u32 {
        if let Some(&d) = memo.get(node) {
            return d;
        }
        let depth = edge_map
            .get(node)
            .map(|deps| {
                deps.iter()
                    .map(|dep| compute_depth(dep, edge_map, memo) + 1)
                    .max()
                    .unwrap_or(0)
            })
            .unwrap_or(0);
        memo.insert(node.to_string(), depth);
        depth
    }

    let cap = max_depth.min(MAX_ALLOWED_DEPTH);
    for (id, _, _) in nodes {
        let depth = compute_depth(id, &edge_map, &mut memo);
        if depth > cap {
            return Err("MAX_DEPTH_EXCEEDED".to_string());
        }
    }

    Ok(memo)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn diamond_dag_is_acyclic_and_depths_accurate() {
        let nodes = vec![
            ("t1".into(), None, vec![]),
            ("t2".into(), None, vec!["t1".into()]),
            ("t3".into(), None, vec!["t1".into()]),
            ("t4".into(), None, vec!["t2".into(), "t3".into()]),
        ];
        let depths = validate_dag_and_depths(&nodes, 3).unwrap();
        assert_eq!(depths["t1"], 0);
        assert_eq!(depths["t2"], 1);
        assert_eq!(depths["t3"], 1);
        assert_eq!(depths["t4"], 2);
    }

    #[test]
    fn detects_self_loop_and_multi_hop_cycles() {
        assert!(detect_cycle(&[("a".into(), vec!["a".into()])]));
        assert!(detect_cycle(&[
            ("a".into(), vec!["b".into()]),
            ("b".into(), vec!["c".into()]),
            ("c".into(), vec!["a".into()]),
        ]));
    }
}
