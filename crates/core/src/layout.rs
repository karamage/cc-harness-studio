//! 有向グラフの自動配置。層に分け、層の中の順番を交差が減るように並べる（簡略な Sugiyama 法）。
use crate::workflow::{Direction, NodeKind, Workflow};
use std::collections::HashMap;

/// 深さ優先でたどり、戻る辺（ループを作る辺）に印を付ける。
pub fn back_edges(wf: &Workflow) -> Vec<bool> {
    let index: HashMap<&str, usize> = wf.nodes.iter().enumerate().map(|(i, n)| (n.id.as_str(), i)).collect();
    let edges: Vec<(usize, usize)> = wf
        .edges
        .iter()
        .map(|e| (index.get(e.from.as_str()).copied().unwrap_or(usize::MAX), index.get(e.to.as_str()).copied().unwrap_or(usize::MAX)))
        .collect();
    back_edges_of(wf.nodes.len(), &edges, &start_order(wf))
}

/// 開始ノードを先にたどると、ループの「戻り」が自然な向きで決まる。
fn start_order(wf: &Workflow) -> Vec<usize> {
    let mut order: Vec<usize> = (0..wf.nodes.len()).collect();
    let has_incoming: Vec<bool> =
        wf.nodes.iter().map(|n| wf.edges.iter().any(|e| e.to == n.id)).collect();
    order.sort_by_key(|&i| {
        let terminal_start = wf.nodes[i].kind == NodeKind::Terminal && !has_incoming[i];
        (!terminal_start, has_incoming[i], i)
    });
    order
}

pub fn back_edges_of(n: usize, edges: &[(usize, usize)], roots: &[usize]) -> Vec<bool> {
    let mut adj: Vec<Vec<(usize, usize)>> = vec![Vec::new(); n];
    for (k, &(a, b)) in edges.iter().enumerate() {
        if a < n && b < n {
            adj[a].push((b, k));
        }
    }
    // 0 = 未訪問、1 = たどっている途中、2 = 済み
    let mut state = vec![0u8; n];
    let mut back = vec![false; edges.len()];
    for &root in roots {
        if state[root] != 0 {
            continue;
        }
        let mut stack: Vec<(usize, usize)> = vec![(root, 0)];
        state[root] = 1;
        while let Some(&mut (v, ref mut i)) = stack.last_mut() {
            if *i < adj[v].len() {
                let (w, k) = adj[v][*i];
                *i += 1;
                match state[w] {
                    0 => {
                        state[w] = 1;
                        stack.push((w, 0));
                    }
                    1 => back[k] = true,
                    _ => {}
                }
            } else {
                state[v] = 2;
                stack.pop();
            }
        }
    }
    back
}

/// 層の番号と層の中の順番を決める。`fixed_rank` があれば層はそれに従う。
pub fn layered(
    n: usize,
    edges: &[(usize, usize)],
    roots: &[usize],
    fixed_rank: Option<&[usize]>,
) -> (Vec<usize>, Vec<usize>) {
    let back = back_edges_of(n, edges, roots);
    let forward: Vec<(usize, usize)> = edges
        .iter()
        .zip(&back)
        .filter(|(e, b)| !**b && e.0 < n && e.1 < n && e.0 != e.1)
        .map(|(e, _)| *e)
        .collect();
    let rank: Vec<usize> = match fixed_rank {
        Some(r) => r.to_vec(),
        None => {
            // 最長路で層を決める
            let mut rank = vec![0usize; n];
            for _ in 0..n {
                let mut changed = false;
                for &(a, b) in &forward {
                    if rank[b] < rank[a] + 1 {
                        rank[b] = rank[a] + 1;
                        changed = true;
                    }
                }
                if !changed {
                    break;
                }
            }
            rank
        }
    };
    let layers = rank.iter().copied().max().map_or(0, |m| m + 1);
    let mut by_layer: Vec<Vec<usize>> = vec![Vec::new(); layers];
    for v in 0..n {
        by_layer[rank[v]].push(v);
    }
    let mut order = vec![0usize; n];
    let set_order = |by_layer: &Vec<Vec<usize>>, order: &mut Vec<usize>| {
        for layer in by_layer {
            for (i, &v) in layer.iter().enumerate() {
                order[v] = i;
            }
        }
    };
    set_order(&by_layer, &mut order);
    // 重心法で数回並べ替える
    for pass in 0..8 {
        let down = pass % 2 == 0;
        let range: Vec<usize> = if down { (1..layers).collect() } else { (0..layers.saturating_sub(1)).rev().collect() };
        for l in range {
            let mut keyed: Vec<(f32, usize)> = by_layer[l]
                .iter()
                .map(|&v| {
                    let neighbors: Vec<usize> = forward
                        .iter()
                        .filter_map(|&(a, b)| {
                            if down && b == v && rank[a] < rank[v] {
                                Some(order[a])
                            } else if !down && a == v && rank[b] > rank[v] {
                                Some(order[b])
                            } else {
                                None
                            }
                        })
                        .collect();
                    let key = if neighbors.is_empty() {
                        order[v] as f32
                    } else {
                        neighbors.iter().sum::<usize>() as f32 / neighbors.len() as f32
                    };
                    (key, v)
                })
                .collect();
            keyed.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal).then(order[a.1].cmp(&order[b.1])));
            by_layer[l] = keyed.into_iter().map(|(_, v)| v).collect();
            set_order(&by_layer, &mut order);
        }
    }
    (rank, order)
}

/// ノードの大きさの見積もり。キャンバスでの描画と同じ式を使う。
pub fn node_size(kind: NodeKind, label: &str) -> (f32, f32) {
    let chars: f32 = label.chars().map(|c| if c.is_ascii() { 0.58 } else { 1.0 }).sum();
    let text_w = chars * 13.0;
    match kind {
        NodeKind::Decision => ((text_w + 96.0).clamp(150.0, 280.0), 76.0),
        NodeKind::Agent => ((text_w + 80.0).clamp(150.0, 260.0), 64.0),
        _ => ((text_w + 72.0).clamp(150.0, 280.0), 60.0),
    }
}

pub const GAP_MAIN: f32 = 64.0;
pub const GAP_CROSS: f32 = 56.0;

/// ワークフローのノードの左上の位置。手で置いた位置はそのまま使う。
pub fn layout_workflow(wf: &Workflow) -> Vec<(f32, f32)> {
    let n = wf.nodes.len();
    if n == 0 {
        return Vec::new();
    }
    if wf.nodes.iter().all(|nd| nd.pos.is_some()) {
        return wf.nodes.iter().map(|nd| nd.pos.unwrap()).collect();
    }
    let index: HashMap<&str, usize> = wf.nodes.iter().enumerate().map(|(i, nd)| (nd.id.as_str(), i)).collect();
    let edges: Vec<(usize, usize)> = wf
        .edges
        .iter()
        .filter_map(|e| Some((*index.get(e.from.as_str())?, *index.get(e.to.as_str())?)))
        .collect();
    let (rank, order) = layered(n, &edges, &start_order(wf), None);
    let sizes: Vec<(f32, f32)> = wf.nodes.iter().map(|nd| node_size(nd.kind, &nd.label)).collect();
    let layers = rank.iter().max().map_or(0, |m| m + 1);
    let horizontal = wf.direction == Direction::LR;
    // 層の太さ（主軸方向）と、層の中の位置（交差軸）を計算する
    let mut layer_main = vec![0f32; layers];
    for v in 0..n {
        let main = if horizontal { sizes[v].0 } else { sizes[v].1 };
        layer_main[rank[v]] = layer_main[rank[v]].max(main);
    }
    let mut layer_start = vec![0f32; layers];
    for l in 1..layers {
        layer_start[l] = layer_start[l - 1] + layer_main[l - 1] + GAP_MAIN;
    }
    let mut by_layer: Vec<Vec<usize>> = vec![Vec::new(); layers];
    for v in 0..n {
        by_layer[rank[v]].push(v);
    }
    for layer in &mut by_layer {
        layer.sort_by_key(|&v| order[v]);
    }
    let cross_len = |layer: &Vec<usize>| -> f32 {
        layer.iter().map(|&v| if horizontal { sizes[v].1 } else { sizes[v].0 }).sum::<f32>()
            + GAP_CROSS * layer.len().saturating_sub(1) as f32
    };
    let widest = by_layer.iter().map(cross_len).fold(0f32, f32::max);
    let mut out = vec![(0f32, 0f32); n];
    for (l, layer) in by_layer.iter().enumerate() {
        let mut c = (widest - cross_len(layer)) / 2.0;
        for &v in layer {
            let (w, h) = sizes[v];
            let main_pad = (layer_main[l] - if horizontal { w } else { h }) / 2.0;
            out[v] = if horizontal {
                (layer_start[l] + main_pad, c)
            } else {
                (c, layer_start[l] + main_pad)
            };
            c += if horizontal { h } else { w } + GAP_CROSS;
        }
    }
    for (v, nd) in wf.nodes.iter().enumerate() {
        if let Some(p) = nd.pos {
            out[v] = p;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::workflow::{parse_mermaid, starter};

    #[test]
    fn marks_the_loop_back_edge_only() {
        let wf = starter("x");
        let back = back_edges(&wf);
        let idx = wf.edges.iter().position(|e| e.from == "verify" && e.to == "work").unwrap();
        assert!(back[idx]);
        assert_eq!(back.iter().filter(|b| **b).count(), 1);
    }

    #[test]
    fn layers_follow_the_flow_and_do_not_overlap() {
        let wf = parse_mermaid("flowchart TD\na-->b\na-->c\nb-->d\nc-->d\nd-->a");
        let pos = layout_workflow(&wf);
        let y = |id: &str| pos[wf.nodes.iter().position(|n| n.id == id).unwrap()].1;
        assert!(y("a") < y("b"));
        assert_eq!(y("b"), y("c"));
        assert!(y("c") < y("d"));
        let x = |id: &str| pos[wf.nodes.iter().position(|n| n.id == id).unwrap()].0;
        assert!((x("b") - x("c")).abs() >= 150.0);
    }

    #[test]
    fn horizontal_direction_lays_out_left_to_right() {
        let wf = parse_mermaid("flowchart LR\na-->b-->c");
        let pos = layout_workflow(&wf);
        assert!(pos[0].0 < pos[1].0 && pos[1].0 < pos[2].0);
        assert_eq!(pos[0].1, pos[1].1);
    }

    #[test]
    fn fixed_ranks_are_respected() {
        let (rank, order) = layered(3, &[(0, 1), (1, 2)], &[0], Some(&[0, 0, 1]));
        assert_eq!(rank, vec![0, 0, 1]);
        assert_ne!(order[0], order[1]);
    }
}
