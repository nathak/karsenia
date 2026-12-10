//! Cycles: the strongly connected parts of the graph with more than one node (or a node that depends on itself), found with Tarjan's
//! algorithm written as a loop, so a chain of ten thousand files cannot overflow the stack.

/// The components of `n` nodes joined by `edges` (from, to) that hold a cycle, each sorted, and the list sorted by its first node.
pub fn cycles(n: usize, edges: &[(u32, u32)]) -> Vec<Vec<u32>> {
    let mut out: Vec<Vec<u32>> = vec![Vec::new(); n];
    let mut selfloop = vec![false; n];
    for &(a, b) in edges {
        if a == b {
            selfloop[a as usize] = true;
        } else {
            out[a as usize].push(b);
        }
    }
    const NONE: u32 = u32::MAX;
    let (mut index, mut low, mut on) = (vec![NONE; n], vec![0u32; n], vec![false; n]);
    let (mut stack, mut found, mut next) = (Vec::new(), Vec::new(), 0u32);
    for root in 0..n {
        if index[root] != NONE {
            continue;
        }
        // (node, position in its list of neighbours)
        let mut work: Vec<(usize, usize)> = vec![(root, 0)];
        index[root] = next;
        low[root] = next;
        next += 1;
        stack.push(root);
        on[root] = true;
        while let Some(&(v, at)) = work.last() {
            if at < out[v].len() {
                if let Some(top) = work.last_mut() {
                    top.1 += 1;
                }
                let w = out[v][at] as usize;
                if index[w] == NONE {
                    index[w] = next;
                    low[w] = next;
                    next += 1;
                    stack.push(w);
                    on[w] = true;
                    work.push((w, 0));
                } else if on[w] {
                    low[v] = low[v].min(index[w]);
                }
            } else {
                work.pop();
                if let Some(&(parent, _)) = work.last() {
                    low[parent] = low[parent].min(low[v]);
                }
                if low[v] == index[v] {
                    let mut part = Vec::new();
                    while let Some(w) = stack.pop() {
                        on[w] = false;
                        part.push(w as u32);
                        if w == v {
                            break;
                        }
                    }
                    if part.len() > 1 || selfloop[v] {
                        part.sort_unstable();
                        found.push(part);
                    }
                }
            }
        }
    }
    found.sort();
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_loops_and_ignores_chains() {
        assert_eq!(cycles(4, &[(0, 1), (1, 2), (2, 0), (2, 3)]), vec![vec![0, 1, 2]]);
        assert!(cycles(3, &[(0, 1), (1, 2)]).is_empty());
        assert_eq!(cycles(2, &[(1, 1)]), vec![vec![1]]);
        assert_eq!(cycles(5, &[(0, 1), (1, 0), (3, 4), (4, 3)]), vec![vec![0, 1], vec![3, 4]]);
    }

    #[test]
    fn a_long_chain_does_not_overflow_the_stack() {
        let n = 200_000u32;
        let edges: Vec<(u32, u32)> = (0..n - 1).map(|i| (i, i + 1)).collect();
        assert!(cycles(n as usize, &edges).is_empty());
        let mut closed = edges;
        closed.push((n - 1, 0));
        assert_eq!(cycles(n as usize, &closed).len(), 1);
    }
}
