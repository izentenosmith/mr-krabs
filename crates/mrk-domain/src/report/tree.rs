//! The category tree as reports show it, and additive roll-up through it (DEC-30 Q9).

use std::collections::BTreeMap;

use mrk_money::{CurrencyCode, Money};

use super::{ReportCategory, ReportError};
use crate::category::{CategoryKind, CategoryNode, sibling_key, tree_parents};

/// A category as a report row: its place in the tree.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TreeRow {
    pub id: String,
    pub parent_id: Option<String>,
    pub depth: u32,
    pub kind: CategoryKind,
    pub name: String,
    pub archived: bool,
    /// Has at least one child in the tree.
    pub is_group: bool,
}

/// The live category tree in display order: depth-first, siblings (and roots) ordered by
/// kind (income first), `sort_order`, accent-insensitive name, then id.
///
/// Nothing live is hidden (X-16): a category whose parent is unknown (not among the live
/// rows) is a root, and a parent cycle — possible only through a sync conflict, M1 #29 F3 —
/// is broken by making its smallest member in sibling order a root. `TreeRow::parent_id` is
/// the parent as placed, so it is `None` for every root.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CategoryTree {
    rows: Vec<TreeRow>,
    /// Row index by category id.
    index: BTreeMap<String, usize>,
}

impl CategoryTree {
    pub fn new(categories: &[ReportCategory]) -> Self {
        let mut by_id: BTreeMap<&str, &ReportCategory> = BTreeMap::new();
        for c in categories {
            by_id.entry(c.id.as_str()).or_insert(c);
        }
        let nodes: BTreeMap<&str, CategoryNode> = by_id
            .values()
            .map(|c| {
                let node = CategoryNode {
                    id: c.id.clone(),
                    parent_id: c.parent_id.clone(),
                    kind: c.kind,
                    live: true,
                    sort_order: c.sort_order,
                    name: c.name.clone(),
                };
                (c.id.as_str(), node)
            })
            .collect();
        let placed = tree_parents(&nodes.values().cloned().collect::<Vec<_>>());
        let parents: BTreeMap<&str, Option<&str>> = by_id
            .keys()
            .map(|id| (*id, placed.get(*id).and_then(|p| p.as_deref())))
            .collect();
        let mut children: BTreeMap<Option<&str>, Vec<&ReportCategory>> = BTreeMap::new();
        for c in by_id.values() {
            children.entry(parents[c.id.as_str()]).or_default().push(c);
        }
        for list in children.values_mut() {
            list.sort_by_cached_key(|c| {
                let (kind, order, name, id) = sibling_key(&nodes[c.id.as_str()]);
                (kind, order, name, id.to_owned())
            });
        }

        let mut rows = Vec::with_capacity(by_id.len());
        // Depth-first, pre-order: push children in reverse so the first is popped first.
        // Effective parents form a forest, so every category is reached exactly once.
        let mut stack: Vec<(&ReportCategory, u32)> = children
            .get(&None)
            .map(|roots| roots.iter().rev().map(|c| (*c, 0)).collect())
            .unwrap_or_default();
        while let Some((c, depth)) = stack.pop() {
            let kids = children.get(&Some(c.id.as_str()));
            rows.push(TreeRow {
                id: c.id.clone(),
                parent_id: parents[c.id.as_str()].map(str::to_owned),
                depth,
                kind: c.kind,
                name: c.name.clone(),
                archived: c.archived,
                is_group: kids.is_some_and(|k| !k.is_empty()),
            });
            if let Some(kids) = kids {
                stack.extend(kids.iter().rev().map(|k| (*k, depth + 1)));
            }
        }
        let index = rows
            .iter()
            .enumerate()
            .map(|(i, r)| (r.id.clone(), i))
            .collect();
        Self { rows, index }
    }

    pub fn rows(&self) -> &[TreeRow] {
        &self.rows
    }

    /// The row for `id`, when the category is in the tree.
    pub fn get(&self, id: &str) -> Option<&TreeRow> {
        self.index.get(id).map(|&i| &self.rows[i])
    }

    /// `id` and every category placed under it, at any depth, in tree order; `None` when
    /// `id` is not in the tree (the drill-down set of a report cell, X-16).
    pub fn subtree(&self, id: &str) -> Option<Vec<&str>> {
        let &start = self.index.get(id)?;
        let depth = self.rows[start].depth;
        // Pre-order: the subtree is the run of deeper rows right after the root.
        let end = self.rows[start + 1..]
            .iter()
            .position(|r| r.depth <= depth)
            .map_or(self.rows.len(), |n| start + 1 + n);
        Some(
            self.rows[start..end]
                .iter()
                .map(|r| r.id.as_str())
                .collect(),
        )
    }

    /// Whether `id` is archived in effect: it or an ancestor as placed (X-16) is archived
    /// (X-19: archive cascades at read time). `false` for an id outside the tree. The one copy
    /// of this rule (X-24): pickers, the category commands, budgets and reports all ask here.
    pub fn archived_in_effect(&self, id: &str) -> bool {
        let mut cur = self.get(id);
        while let Some(row) = cur {
            if row.archived {
                return true;
            }
            cur = row.parent_id.as_deref().and_then(|p| self.get(p));
        }
        false
    }

    /// The names from the root as placed (X-16) down to `id`: `["Comida", "Supermercado"]`.
    /// `None` for an id outside the tree.
    pub fn path(&self, id: &str) -> Option<Vec<&str>> {
        let mut names = Vec::new();
        let mut cur = Some(self.get(id)?);
        // The tree is acyclic as placed (X-16), so the walk up ends at a root.
        while let Some(row) = cur {
            names.push(row.name.as_str());
            cur = row.parent_id.as_deref().and_then(|p| self.get(p));
        }
        names.reverse();
        Some(names)
    }

    /// Rolls `own` amounts up the tree: every row = its own amount + all its descendants'.
    /// Every row of the tree is in the result (zero when nothing is under it); amounts on ids
    /// outside the tree are ignored. All amounts must be in `base`.
    pub fn rollup(
        &self,
        own: &BTreeMap<String, Money>,
        base: CurrencyCode,
    ) -> Result<BTreeMap<String, Money>, ReportError> {
        let mut totals: Vec<Money> = self
            .rows
            .iter()
            .map(|r| own.get(&r.id).copied().unwrap_or(Money::zero(base)))
            .collect();
        // Rows are in pre-order, so walking them backwards finishes every subtree before its
        // parent is reached.
        for i in (0..self.rows.len()).rev() {
            if let Some(p) = self.rows[i]
                .parent_id
                .as_deref()
                .and_then(|p| self.index.get(p))
            {
                totals[*p] = totals[*p].checked_add(totals[i])?;
            }
        }
        Ok(self
            .rows
            .iter()
            .zip(totals)
            .map(|(r, t)| (r.id.clone(), t))
            .collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cat(id: &str, parent: Option<&str>, archived: bool) -> ReportCategory {
        ReportCategory {
            id: id.into(),
            parent_id: parent.map(Into::into),
            kind: CategoryKind::Expense,
            archived,
            sort_order: 0,
            name: id.into(),
        }
    }

    fn sorted(id: &str, parent: Option<&str>, sort: i64) -> ReportCategory {
        ReportCategory {
            sort_order: sort,
            ..cat(id, parent, false)
        }
    }

    #[test]
    fn archived_in_effect_follows_the_placed_ancestors() {
        let tree = CategoryTree::new(&[
            cat("root", None, true),
            cat("mid", Some("root"), false),
            cat("leaf", Some("mid"), false),
            cat("other", None, false),
            // Parent not among the rows: a root, so nothing above it can archive it.
            cat("orphan", Some("gone"), false),
            // A cycle is cut, so the walk ends.
            cat("x", Some("y"), false),
            cat("y", Some("x"), false),
        ]);
        for id in ["root", "mid", "leaf"] {
            assert!(tree.archived_in_effect(id), "{id}");
        }
        for id in ["other", "orphan", "x", "y", "unknown"] {
            assert!(!tree.archived_in_effect(id), "{id}");
        }
    }

    /// M9/DEC-902 Q5: a category's path runs from its root as placed down to it, so an
    /// orphan or a cycle's cut member starts a path; an archived category keeps its path.
    #[test]
    fn path_runs_from_the_placed_root_down_to_the_category() {
        let tree = CategoryTree::new(&[
            cat("root", None, false),
            cat("mid", Some("root"), false),
            cat("leaf", Some("mid"), true),
            cat("orphan", Some("gone"), false),
            cat("x", Some("y"), false),
            cat("y", Some("x"), false),
        ]);
        assert_eq!(tree.path("leaf"), Some(vec!["root", "mid", "leaf"]));
        assert_eq!(tree.path("root"), Some(vec!["root"]));
        assert_eq!(tree.path("orphan"), Some(vec!["orphan"]));
        // The cycle is cut at x (smallest by sibling order), which becomes y's root.
        assert_eq!(tree.path("x"), Some(vec!["x"]));
        assert_eq!(tree.path("y"), Some(vec!["x", "y"]));
        assert_eq!(tree.path("gone"), None);
    }

    /// A subtree is its root and everything placed under it, in tree order; a leaf is alone,
    /// and an id outside the tree has none.
    #[test]
    fn subtree_is_the_root_and_all_its_descendants() {
        let tree = CategoryTree::new(&[
            sorted("housing", None, 2),
            sorted("delivery", Some("food"), 2),
            sorted("organic", Some("super"), 1),
            sorted("super", Some("food"), 1),
            sorted("food", None, 1),
        ]);
        assert_eq!(
            tree.subtree("food"),
            Some(vec!["food", "super", "organic", "delivery"])
        );
        assert_eq!(tree.subtree("super"), Some(vec!["super", "organic"]));
        assert_eq!(tree.subtree("delivery"), Some(vec!["delivery"]));
        assert_eq!(tree.subtree("housing"), Some(vec!["housing"]));
        assert_eq!(tree.subtree("gone"), None);
    }
}
