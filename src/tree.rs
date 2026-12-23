//! The public betting tree: every action sequence allowed by the bet-size abstraction.
//!
//! Cards are not part of this tree. New streets are implicit: a child simply has a later
//! `street` than its parent.

use crate::betting::{Action, MAX_PLAYERS, Outcome, Rules, State};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
#[repr(u8)]
pub enum NodeKind {
    Decision,
    FoldOut,
    Showdown,
}

/// 16 bytes, children stored contiguously.
#[derive(Clone, Copy, Debug)]
pub struct Node {
    pub first_child: u32,
    pub parent: u32,
    /// Index among decision nodes or among terminals, depending on `kind`.
    pub index: u32,
    pub player: u8,
    pub street: u8,
    pub num_actions: u8,
    pub kind: NodeKind,
}

impl Node {
    pub fn children(&self) -> std::ops::Range<usize> {
        let first = self.first_child as usize;
        first..first + self.num_actions as usize
    }
}

/// Chips and folds at the end of a hand.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Terminal {
    pub committed: [i32; MAX_PLAYERS],
    pub folded: u16,
    /// Street on which the betting ended.
    pub street: u8,
}

pub struct Tree {
    pub rules: Rules,
    pub nodes: Vec<Node>,
    /// `actions[i]` leads from `nodes[i].parent` to node `i` (meaningless for the root).
    pub actions: Vec<Action>,
    pub terminals: Vec<Terminal>,
    pub num_decisions: usize,
    /// Decisions on the line that was played, each with the node that it led to.
    pub line: Vec<(u32, u32)>,
}

/// Size of a tree without building it.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct TreeStats {
    pub nodes: u64,
    pub terminals: u64,
    /// Decision nodes per street.
    pub decisions: [u64; 4],
    /// Sum of action counts over the decision nodes of each street.
    pub actions: [u64; 4],
}

impl Tree {
    /// Builds the tree, giving up once it exceeds `max_nodes`.
    pub fn build(rules: &Rules, max_nodes: usize) -> Result<Tree, String> {
        let mut tree = Tree {
            rules: rules.clone(),
            nodes: Vec::new(),
            actions: vec![Action::Check],
            terminals: Vec::new(),
            num_decisions: 0,
            line: Vec::new(),
        };
        let (state, outcome) = rules.start();
        tree.nodes.push(Node {
            first_child: 0,
            parent: u32::MAX,
            index: 0,
            player: 0,
            street: state.street,
            num_actions: 0,
            kind: NodeKind::Decision,
        });
        tree.expand(0, &state, outcome, max_nodes.min(u32::MAX as usize))?;
        Ok(tree)
    }

    fn expand(&mut self, id: usize, state: &State, outcome: Outcome, max_nodes: usize) -> Result<(), String> {
        let kind = match outcome {
            Outcome::Decision => NodeKind::Decision,
            Outcome::FoldOut => NodeKind::FoldOut,
            Outcome::Showdown => NodeKind::Showdown,
        };
        self.nodes[id].kind = kind;
        self.nodes[id].street = state.street;
        if kind != NodeKind::Decision {
            self.nodes[id].index = self.terminals.len() as u32;
            self.terminals.push(Terminal {
                committed: state.committed,
                folded: state.folded,
                street: state.street,
            });
            return Ok(());
        }
        let actions = self.rules.actions(state);
        let first = self.nodes.len();
        if first + actions.len() > max_nodes {
            return Err(format!(
                "the betting tree has more than {max_nodes} nodes; use fewer sizes, fewer raises or fewer callers"
            ));
        }
        let node = &mut self.nodes[id];
        node.first_child = first as u32;
        node.num_actions = actions.len() as u8;
        node.player = state.to_act as u8;
        node.index = self.num_decisions as u32;
        self.num_decisions += 1;
        if let Some(played) = self.rules.played(state) {
            let at = actions.iter().position(|&a| a == played).expect("what was played is always possible");
            self.line.push((id as u32, (first + at) as u32));
        }
        for &action in &actions {
            self.nodes.push(Node {
                first_child: 0,
                parent: id as u32,
                index: 0,
                player: 0,
                street: state.street,
                num_actions: 0,
                kind: NodeKind::Decision,
            });
            self.actions.push(action);
        }
        for (i, &action) in actions.iter().enumerate() {
            let (next, outcome) = self.rules.apply(state, action);
            self.expand(first + i, &next, outcome, max_nodes)?;
        }
        Ok(())
    }

    /// Counts nodes without storing them, stopping early after `limit` nodes.
    pub fn measure(rules: &Rules, limit: u64) -> TreeStats {
        fn rec(rules: &Rules, state: &State, outcome: Outcome, limit: u64, t: &mut TreeStats) {
            t.nodes += 1;
            if outcome != Outcome::Decision {
                t.terminals += 1;
                return;
            }
            let actions = rules.actions(state);
            t.decisions[state.street as usize] += 1;
            t.actions[state.street as usize] += actions.len() as u64;
            for a in actions {
                if t.nodes >= limit {
                    return;
                }
                let (next, outcome) = rules.apply(state, a);
                rec(rules, &next, outcome, limit, t);
            }
        }
        let mut stats = TreeStats::default();
        let (state, outcome) = rules.start();
        rec(rules, &state, outcome, limit, &mut stats);
        stats
    }

    pub fn stats(&self) -> TreeStats {
        let mut t = TreeStats { nodes: self.nodes.len() as u64, ..Default::default() };
        for n in &self.nodes {
            if n.kind == NodeKind::Decision {
                t.decisions[n.street as usize] += 1;
                t.actions[n.street as usize] += n.num_actions as u64;
            } else {
                t.terminals += 1;
            }
        }
        t
    }

    /// Actions available at a decision node, in child order.
    pub fn actions_at(&self, id: usize) -> &[Action] {
        &self.actions[self.nodes[id].children()]
    }

    /// Node ids from the root to `id`, inclusive.
    pub fn path(&self, id: usize) -> Vec<usize> {
        let mut path = vec![id];
        while let Some(&last) = path.last()
            && last != 0
        {
            path.push(self.nodes[last].parent as usize);
        }
        path.reverse();
        path
    }

    /// Replays the betting up to a node.
    pub fn state_at(&self, id: usize) -> State {
        let mut state = self.rules.start().0;
        for &n in &self.path(id)[1..] {
            state = self.rules.apply(&state, self.actions[n]).0;
        }
        state
    }

    /// The action sequence leading to a node, e.g. `SB raise 2.5bb, BB call`.
    pub fn describe_line(&self, id: usize) -> String {
        let mut state = self.rules.start().0;
        let mut parts = Vec::new();
        for &n in &self.path(id)[1..] {
            let who = &self.rules.names[state.to_act];
            parts.push(format!("{who} {}", self.rules.describe(&state, self.actions[n])));
            state = self.rules.apply(&state, self.actions[n]).0;
        }
        parts.join(", ")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Config;

    fn rules(toml: &str) -> Rules {
        Rules::new(&Config::from_toml(toml).unwrap()).unwrap()
    }

    #[test]
    fn push_fold_tree() {
        let r = rules("[game]\nstacks = [10, 10]\n[preflop]\nlimp = \"none\"\nopen = \"allin\"");
        let t = Tree::build(&r, 1000).unwrap();
        // SB fold/all-in, BB fold/call: two decisions, three terminals.
        assert_eq!((t.nodes.len(), t.num_decisions, t.terminals.len()), (5, 2, 3));
        assert_eq!(t.describe_line(4), "SB all-in 10bb, BB call 9bb");
    }

    #[test]
    fn measure_agrees_with_build() {
        let r = rules("[game]\nstacks = [40, 40, 40]\n[postflop]\nbet = [\"50%\", \"100%\"]");
        let t = Tree::build(&r, 10_000_000).unwrap();
        assert_eq!(t.stats(), Tree::measure(&r, u64::MAX));
        assert!(Tree::build(&r, 1000).is_err());
    }

    #[test]
    fn the_played_line_is_in_the_tree() {
        let r = rules(
            "[game]\nstacks = [30, 30, 30, 30]\n[played]\nline = \"c c c x / x b1.1 c f c / x b3.3 f f\"\nplayer = \"BB\"",
        );
        let t = Tree::build(&r, 10_000_000).unwrap();
        assert_eq!(t.line.len(), 13);
        // Every step goes on where the last one ended.
        assert!(t.line[0].0 == 0 && t.line.windows(2).all(|w| w[0].1 == w[1].0));
        let end = t.line.last().unwrap().1 as usize;
        assert_eq!(t.nodes[end].kind, NodeKind::FoldOut);
        assert!(t.describe_line(end).ends_with("BB bet 3.3bb (45%), CO fold, SB fold"), "{}", t.describe_line(end));
        assert_eq!(t.stats(), Tree::measure(&r, u64::MAX));
    }

    #[test]
    fn structure_is_consistent() {
        let r = rules("[game]\nstacks = [25, 60, 40]\nante = 0.1");
        let t = Tree::build(&r, 10_000_000).unwrap();
        let total: i32 = r.start_stacks.iter().sum();
        for (id, node) in t.nodes.iter().enumerate() {
            for c in node.children() {
                assert_eq!(t.nodes[c].parent as usize, id);
            }
            // Chips are conserved along every path.
            if id % 97 == 0 {
                let s = t.state_at(id);
                assert_eq!(s.stack.iter().sum::<i32>() + s.pot(), total);
                assert!(s.stack.iter().all(|&c| c >= 0));
                if node.kind == NodeKind::Decision {
                    assert_eq!((s.to_act as u8, s.street), (node.player, node.street));
                }
            }
        }
    }
}
