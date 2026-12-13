// This file is part of Stratagram: https://github.com/shinsterneck/stratagram
// Copyright 2026 Shin Sterneck. Licensed under the Apache License, Version 2.0 (see LICENSE).
// SPDX-License-Identifier: Apache-2.0

//! Automatic layouts for devices. Works on plain boxes and edges, so it
//! knows nothing about the editor; positions come back as top left corners
//! with an arbitrary origin, and the caller moves them into place.

use crate::model::Pt;
use std::collections::VecDeque;
use std::f64::consts::TAU;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Layout {
    /// Layers from the most "upstream" device (internet, firewall...) down.
    Hierarchy,
    /// The same, left to right.
    HierarchyLr,
    /// Rings around a hub.
    Radial,
    Circle,
    Grid,
    /// Spring embedder: linked devices pull together, all push apart.
    Force,
    /// Clean up what is there: rows and columns aligned, devices centered
    /// over what they link to, overlaps cleared, with small moves only.
    Tidy,
}

impl Layout {
    pub fn parse(s: &str) -> Option<Layout> {
        Some(match s {
            "hierarchy" => Layout::Hierarchy,
            "hierarchy-lr" => Layout::HierarchyLr,
            "radial" => Layout::Radial,
            "circle" => Layout::Circle,
            "grid" => Layout::Grid,
            "force" => Layout::Force,
            "tidy" => Layout::Tidy,
            _ => return None,
        })
    }

    pub fn name(self) -> &'static str {
        match self {
            Layout::Hierarchy => "hierarchy",
            Layout::HierarchyLr => "left-to-right hierarchy",
            Layout::Radial => "radial",
            Layout::Circle => "circle",
            Layout::Grid => "grid",
            Layout::Force => "force-directed",
            Layout::Tidy => "tidy",
        }
    }
}

#[derive(Clone, Debug)]
pub struct Node {
    pub w: f64,
    pub h: f64,
    /// Current top left corner (the force layout starts from here).
    pub pos: Pt,
    /// Lower is further upstream: becomes the root of hierarchies.
    pub rank: u8,
    /// Device type; devices of one type sharing a neighbor are peers (a
    /// redundant pair) and share a row in hierarchies.
    pub kind: String,
    /// Position of the device's layer in the layer list. In hierarchies,
    /// later layers go below earlier ones, never on the same row.
    pub layer: usize,
    pub cluster: bool,
}

/// How far upstream a device type sits in a typical network.
pub fn kind_rank(kind: &str) -> u8 {
    match kind {
        "internet" | "cloud" | "aws" | "azure" | "google cloud" | "alibaba cloud" | "telekom cloud" | "stackit" | "cloud proxy"
        | "zscaler" | "aws transit gateway" => 0,
        "aws direct connect gateway" => 1,
        "firewall" => 1,
        "router" | "ospf router" | "bgp reflector" => 2,
        "load balancer" | "aci l3out" => 3,
        "switch" | "virtual switch" | "distributed virtual switch" | "lan fabric" | "san fabric" | "converged fabric" | "ai fabric" => 4,
        "patch panel" => 5,
        "wlan controller" => 4,
        "access point" | "standalone ap" | "managed ap" => 5,
        "server" | "client" => 6,
        _ => 5,
    }
}

/// Top left corners for `nodes`, linked by `edges` (index pairs).
#[cfg(test)]
pub fn arrange(kind: Layout, nodes: &[Node], edges: &[(usize, usize)], gap: f64) -> Vec<Pt> {
    arrange_with_labels(kind, nodes, edges, &[], gap)
}

/// A link's label, for keeping room for it: its box and the free line
/// wanted on each side.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct LabelRoom {
    pub w: f64,
    pub h: f64,
    pub margin: f64,
}

impl LabelRoom {
    /// Room across x and y: the box plus the margin on both sides.
    fn total(&self) -> Pt {
        if self.w <= 0.0 && self.h <= 0.0 {
            return Pt::default();
        }
        Pt::new(self.w + 2.0 * self.margin, self.h + 2.0 * self.margin)
    }
}

/// [`arrange`] with the label of each edge (`rooms[i]` for `edges[i]`):
/// linked devices are kept far enough apart for it and its margin.
pub fn arrange_with_labels(kind: Layout, nodes: &[Node], edges: &[(usize, usize)], rooms: &[LabelRoom], gap: f64) -> Vec<Pt> {
    if matches!(kind, Layout::Hierarchy | Layout::HierarchyLr) && nodes.iter().any(|n| n.cluster) {
        return clustered(kind, nodes, edges, rooms, gap);
    }
    arrange_anchored(kind, nodes, edges, rooms, &[], gap)
}

fn arrange_anchored(kind: Layout, nodes: &[Node], edges: &[(usize, usize)], rooms: &[LabelRoom], anchors: &[(f64, f64)], gap: f64) -> Vec<Pt> {
    let g = Graph::new(nodes, edges, rooms, anchors);
    // Layouts that do not look at single links keep at least that much
    // room everywhere.
    let roomy = g.rooms.values().map(|r| r.total()).fold(gap, |m, r| m.max(r.x).max(r.y));
    let centers = match kind {
        Layout::Hierarchy => g.pack(|c| g.hierarchy(c, gap, false), gap, false),
        Layout::HierarchyLr => g.pack(|c| g.hierarchy(c, gap, true), gap, true),
        Layout::Radial => g.pack(|c| g.radial(c, roomy), gap, false),
        Layout::Circle => g.circle(roomy),
        Layout::Grid => g.grid(roomy),
        Layout::Force => g.pack(|c| g.force(c, gap), gap, false),
        // Where the devices are, so nothing is packed or moved as a whole.
        Layout::Tidy => g.tidy(gap),
    };
    centers.iter().zip(nodes).map(|(c, n)| Pt::new(c.x - n.w / 2.0, c.y - n.h / 2.0)).collect()
}

const CLUSTER_PAD: f64 = 40.0;

fn clustered(kind: Layout, nodes: &[Node], edges: &[(usize, usize)], rooms: &[LabelRoom], gap: f64) -> Vec<Pt> {
    let room = |e: usize| rooms.get(e).copied().unwrap_or_default();
    let mut clusters: std::collections::BTreeMap<usize, Vec<usize>> = std::collections::BTreeMap::new();
    for (i, n) in nodes.iter().enumerate().filter(|(_, n)| n.cluster) {
        clusters.entry(n.layer).or_default().push(i);
    }
    let band = clusters.keys().next().copied().unwrap_or(0);
    let mut outer: Vec<Node> = vec![];
    let mut outer_of = vec![usize::MAX; nodes.len()];
    for (i, n) in nodes.iter().enumerate().filter(|(_, n)| !n.cluster) {
        outer_of[i] = outer.len();
        outer.push(n.clone());
    }
    let mut inner: Vec<(usize, Vec<usize>, Vec<Pt>, Pt)> = vec![];
    for (layer, members) in &clusters {
        let local = |i: usize| members.iter().position(|&m| m == i);
        let entry = |i: usize| {
            edges.iter().any(|&(a, b)| {
                let other = if a == i { b } else if b == i { a } else { return false };
                local(other).is_none() && nodes[other].rank < nodes[i].rank
            })
        };
        let entries: Vec<bool> = members.iter().map(|&i| entry(i)).collect();
        let any_entry = entries.contains(&true);
        let sub: Vec<Node> = members
            .iter()
            .zip(&entries)
            .map(|(&i, &e)| {
                let rank = if !any_entry { nodes[i].rank } else if e { 0 } else { nodes[i].rank.max(1) };
                Node { cluster: false, rank, ..nodes[i].clone() }
            })
            .collect();
        let (mut sub_edges, mut sub_rooms) = (vec![], vec![]);
        for (e, &(a, b)) in edges.iter().enumerate() {
            if let (Some(a), Some(b)) = (local(a), local(b)) {
                sub_edges.push((a, b));
                sub_rooms.push(room(e));
            }
        }
        let placed = arrange_with_labels(kind, &sub, &sub_edges, &sub_rooms, gap);
        let (mut lo, mut hi) = (Pt::new(f64::MAX, f64::MAX), Pt::new(f64::MIN, f64::MIN));
        for (p, n) in placed.iter().zip(&sub) {
            lo = Pt::new(lo.x.min(p.x), lo.y.min(p.y));
            hi = Pt::new(hi.x.max(p.x + n.w), hi.y.max(p.y + n.h));
        }
        let size = Pt::new(hi.x - lo.x + 2.0 * CLUSTER_PAD, hi.y - lo.y + 2.0 * CLUSTER_PAD);
        let rank = members.iter().map(|&i| nodes[i].rank).min().unwrap_or(0);
        for &i in members {
            outer_of[i] = outer.len();
        }
        outer.push(Node { w: size.x, h: size.y, pos: Pt::default(), rank, kind: format!("location {layer}"), layer: band, cluster: false });
        let offsets = placed.iter().map(|p| p.sub(lo).add(Pt::new(CLUSTER_PAD, CLUSTER_PAD))).collect();
        inner.push((outer.len() - 1, members.clone(), offsets, size));
    }
    let horizontal = kind == Layout::HierarchyLr;
    let mut anchor = vec![0.0; nodes.len()];
    for (_, members, offsets, size) in &inner {
        for (&i, off) in members.iter().zip(offsets) {
            anchor[i] = if horizontal { off.y + nodes[i].h / 2.0 - size.y / 2.0 } else { off.x + nodes[i].w / 2.0 - size.x / 2.0 };
        }
    }
    let (mut outer_edges, mut outer_rooms, mut outer_anchors) = (vec![], vec![], vec![]);
    for (e, &(a0, b0)) in edges.iter().enumerate() {
        let (a, b) = (outer_of[a0], outer_of[b0]);
        if a != b && a != usize::MAX && b != usize::MAX {
            outer_edges.push((a, b));
            outer_rooms.push(room(e));
            outer_anchors.push((anchor[a0], anchor[b0]));
        }
    }
    let mut placed = arrange_anchored(kind, &outer, &outer_edges, &outer_rooms, &outer_anchors, gap);
    let across = |p: Pt, n: &Node| if horizontal { (p.x, p.x + n.w) } else { (p.y, p.y + n.h) };
    let spans: Vec<(usize, (f64, f64))> = inner.iter().map(|b| (b.0, across(placed[b.0], &outer[b.0]))).collect();
    for &(a, (a0, a1)) in &spans {
        let top = spans
            .iter()
            .filter(|(_, (b0, b1))| ((b0 + b1) - (a0 + a1)).abs() < 1.0)
            .map(|(_, (b0, _))| *b0)
            .fold(a0, f64::min);
        if horizontal {
            placed[a].x = top;
        } else {
            placed[a].y = top;
        }
    }
    let along = |p: Pt, n: &Node| if horizontal { (p.y, p.y + n.h) } else { (p.x, p.x + n.w) };
    let mid = |(a, b): (f64, f64)| (a + b) / 2.0;
    for (o, members, offsets, _) in &inner {
        let o = *o;
        let pulls: Vec<f64> = members
            .iter()
            .zip(offsets)
            .flat_map(|(&i, off)| {
                let at = mid(along(placed[o].add(*off), &nodes[i]));
                edges
                    .iter()
                    .filter_map(move |&(a, b)| if a == i { Some(b) } else if b == i { Some(a) } else { None })
                    .filter(|&j| !members.contains(&j) && !nodes[j].cluster)
                    .map(move |j| (j, at))
            })
            .filter(|&(j, _)| {
                let (b0, b1) = across(placed[outer_of[j]], &outer[outer_of[j]]);
                let (c0, c1) = across(placed[o], &outer[o]);
                b1 <= c0 || c1 <= b0
            })
            .map(|(j, at)| mid(along(placed[outer_of[j]], &outer[outer_of[j]])) - at)
            .collect();
        if pulls.is_empty() {
            continue;
        }
        let mut shift = pulls.iter().sum::<f64>() / pulls.len() as f64;
        let (a0, a1) = along(placed[o], &outer[o]);
        let (c0, c1) = across(placed[o], &outer[o]);
        for (k, n) in outer.iter().enumerate() {
            let (b0, b1) = across(placed[k], n);
            if k == o || b1 <= c0 || c1 <= b0 {
                continue;
            }
            let (n0, n1) = along(placed[k], n);
            if n0 >= a1 {
                shift = shift.min(n0 - gap - a1);
            } else if n1 <= a0 {
                shift = shift.max(n1 + gap - a0);
            }
        }
        if horizontal {
            placed[o].y += shift;
        } else {
            placed[o].x += shift;
        }
    }
    let mut out: Vec<Pt> = (0..nodes.len()).map(|i| placed.get(outer_of[i]).copied().unwrap_or_default()).collect();
    for (o, members, offsets, _) in inner {
        for (&i, off) in members.iter().zip(offsets) {
            out[i] = placed[o].add(off);
        }
    }
    out
}

/// Depth below the BFS root, and the node it was reached from.
type Reached = (usize, Option<usize>);

struct Graph<'a> {
    nodes: &'a [Node],
    adj: Vec<Vec<usize>>,
    /// The labels on the links between two nodes (the largest of them),
    /// keyed by (smaller, larger) node index.
    rooms: std::collections::HashMap<(usize, usize), LabelRoom>,
    anchors: std::collections::HashMap<(usize, usize), (f64, f64)>,
}

impl<'a> Graph<'a> {
    fn new(nodes: &'a [Node], edges: &[(usize, usize)], rooms: &[LabelRoom], anchors: &[(f64, f64)]) -> Self {
        let mut anchor_of: std::collections::HashMap<(usize, usize), (f64, f64)> = std::collections::HashMap::new();
        let mut adj = vec![vec![]; nodes.len()];
        let mut room_of: std::collections::HashMap<(usize, usize), LabelRoom> = std::collections::HashMap::new();
        for (e, &(a, b)) in edges.iter().enumerate() {
            if a == b || a >= nodes.len() || b >= nodes.len() {
                continue;
            }
            if !adj[a].contains(&b) {
                adj[a].push(b);
                adj[b].push(a);
            }
            if let Some(&(at_a, at_b)) = anchors.get(e) {
                for (at, from, to) in [(at_a, a, b), (at_b, b, a)] {
                    let slot = anchor_of.entry((from, to)).or_default();
                    *slot = (slot.0 + at, slot.1 + 1.0);
                }
            }
            if let Some(r) = rooms.get(e).filter(|r| r.w > 0.0 || r.h > 0.0) {
                let slot = room_of.entry((a.min(b), a.max(b))).or_default();
                *slot = LabelRoom { w: slot.w.max(r.w), h: slot.h.max(r.h), margin: slot.margin.max(r.margin) };
            }
        }
        Graph { nodes, adj, rooms: room_of, anchors: anchor_of }
    }

    fn anchor(&self, at: usize, to: usize) -> f64 {
        self.anchors.get(&(at, to)).map_or(0.0, |(sum, n)| sum / n)
    }

    /// Room for the labels on the links between `a` and `b` (zero if none),
    /// across x and y, margins included.
    fn room(&self, a: usize, b: usize) -> Pt {
        self.label(a, b).total()
    }

    fn label(&self, a: usize, b: usize) -> LabelRoom {
        self.rooms.get(&(a.min(b), a.max(b))).copied().unwrap_or_default()
    }

    fn diag(&self, i: usize) -> f64 {
        self.nodes[i].w.hypot(self.nodes[i].h)
    }

    /// Most upstream node of `members`: lowest rank, then most links.
    fn root(&self, members: &[usize]) -> usize {
        *members
            .iter()
            .min_by_key(|&&i| (self.nodes[i].layer, self.nodes[i].rank, usize::MAX - self.adj[i].len(), i))
            .unwrap()
    }

    /// Connected components, each in BFS order from its root.
    fn components(&self) -> Vec<Vec<usize>> {
        let mut seen = vec![false; self.nodes.len()];
        let mut out = vec![];
        for start in 0..self.nodes.len() {
            if seen[start] {
                continue;
            }
            // Collect the component, then walk it again from its root.
            let mut members = vec![];
            let mut queue = VecDeque::from([start]);
            seen[start] = true;
            while let Some(i) = queue.pop_front() {
                members.push(i);
                for &j in &self.adj[i] {
                    if !seen[j] {
                        seen[j] = true;
                        queue.push_back(j);
                    }
                }
            }
            let (order, _) = self.bfs(self.root(&members));
            out.push(order);
        }
        // Big components first, so packing reads naturally.
        out.sort_by_key(|c| std::cmp::Reverse(c.len()));
        out
    }

    /// BFS order from `root` and each reached node's (depth, parent).
    fn bfs(&self, root: usize) -> (Vec<usize>, Vec<Option<Reached>>) {
        let mut info = vec![None; self.nodes.len()];
        info[root] = Some((0, None));
        let mut order = vec![];
        let mut queue = VecDeque::from([root]);
        while let Some(i) = queue.pop_front() {
            order.push(i);
            let depth = info[i].unwrap().0;
            // Visit upstream neighbors first, for a stable, sensible order.
            let mut next: Vec<usize> = self.adj[i].iter().copied().filter(|j| info[*j].is_none()).collect();
            next.sort_by_key(|&j| (self.nodes[j].rank, j));
            for j in next {
                info[j] = Some((depth + 1, Some(i)));
                queue.push_back(j);
            }
        }
        (order, info)
    }

    /// Lay out each component with `place` (centers for its members) and set
    /// the components side by side (or one under another for `stack`),
    /// aligned at the top (or left).
    fn pack(&self, place: impl Fn(&[usize]) -> Vec<(usize, Pt)>, gap: f64, stack: bool) -> Vec<Pt> {
        let mut out = vec![Pt::default(); self.nodes.len()];
        let mut cursor = 0.0;
        for comp in self.components() {
            let placed = place(&comp);
            let (mut x0, mut y0, mut x1) = (f64::MAX, f64::MAX, f64::MIN);
            let mut y1 = f64::MIN;
            for &(i, c) in &placed {
                let n = &self.nodes[i];
                x0 = x0.min(c.x - n.w / 2.0);
                x1 = x1.max(c.x + n.w / 2.0);
                y0 = y0.min(c.y - n.h / 2.0);
                y1 = y1.max(c.y + n.h / 2.0);
            }
            let shift = if stack { Pt::new(-x0, cursor - y0) } else { Pt::new(cursor - x0, -y0) };
            for (i, c) in placed {
                out[i] = c.add(shift);
            }
            cursor += if stack { y1 - y0 } else { x1 - x0 } + 2.0 * gap;
        }
        out
    }

    /// Layered layout of one component: BFS depth from its root gives the
    /// layer, median sweeps reduce crossings, then Brandes–Köpf places the
    /// nodes and each row moves toward its neighbors without overlapping.
    /// Peer groups: devices of the same type with a neighbor in common, like
    /// two firewalls of an HA pair on one switch. Returns a group id per node.
    fn peer_groups(&self, comp: &[usize]) -> Vec<usize> {
        let mut parent: Vec<usize> = (0..self.nodes.len()).collect();
        fn find(parent: &mut [usize], i: usize) -> usize {
            let mut r = i;
            while parent[r] != r {
                r = parent[r];
            }
            parent[i] = r;
            r
        }
        // Neighbors of `a` other than `b`.
        let others = |a: usize, b: usize| {
            let mut v: Vec<usize> = self.adj[a].iter().copied().filter(|&x| x != b).collect();
            v.sort_unstable();
            v.dedup();
            v
        };
        for &i in comp {
            let ns = &self.adj[i];
            for (a, &j) in ns.iter().enumerate() {
                for &k in &ns[a + 1..] {
                    let (nj, nk) = (&self.nodes[j], &self.nodes[k]);
                    if j == k || nj.kind != nk.kind || nj.layer != nk.layer {
                        continue;
                    }
                    // Two of a type on a shared neighbor are peers when that
                    // neighbor is of another type (an HA pair on its switch),
                    // or they are not linked to each other (two access
                    // switches on one core). Linked to each other, they are
                    // peers only with the same other neighbors (a core pair):
                    // a core switch and the access switch below it are not.
                    let peers = self.nodes[i].kind != nj.kind || !self.adj[j].contains(&k) || others(j, k) == others(k, j);
                    if peers {
                        let (rj, rk) = (find(&mut parent, j), find(&mut parent, k));
                        parent[rj] = rk;
                    }
                }
            }
        }
        (0..self.nodes.len()).map(|i| find(&mut parent, i)).collect()
    }

    /// Row of each node: BFS depth over peer groups from the root's group,
    /// so peers share a row and links never skip a row.
    fn group_depths(&self, comp: &[usize], group: &[usize]) -> Vec<usize> {
        let mut members: std::collections::HashMap<usize, Vec<usize>> = std::collections::HashMap::new();
        for &i in comp {
            members.entry(group[i]).or_default().push(i);
        }
        let mut gdepth: std::collections::HashMap<usize, usize> = std::collections::HashMap::new();
        // From the root, and from every other device as far upstream when
        // that is the internet, a cloud, a firewall or a router: two
        // internet uplinks each with their own router and firewall make two
        // columns side by side, not one long chain through both.
        let (root_layer, root_rank) = (self.nodes[comp[0]].layer, self.nodes[comp[0]].rank);
        let mut queue = VecDeque::new();
        for &i in comp {
            let top = i == comp[0] || (root_rank <= 2 && self.nodes[i].layer == root_layer && self.nodes[i].rank == root_rank);
            if top && !gdepth.contains_key(&group[i]) {
                gdepth.insert(group[i], 0);
                queue.push_back(group[i]);
            }
        }
        while let Some(g) = queue.pop_front() {
            let d = gdepth[&g];
            for &m in &members[&g] {
                for &j in &self.adj[m] {
                    if let std::collections::hash_map::Entry::Vacant(e) = gdepth.entry(group[j]) {
                        e.insert(d + 1);
                        queue.push_back(group[j]);
                    }
                }
            }
        }
        // Rows: by layer first (later layers below), then by depth.
        let key = |i: usize| (self.nodes[i].layer, gdepth[&group[i]]);
        let mut keys: Vec<(usize, usize)> = comp.iter().map(|&i| key(i)).collect();
        keys.sort_unstable();
        keys.dedup();
        let mut depth = vec![0; self.nodes.len()];
        for &i in comp {
            depth[i] = keys.binary_search(&key(i)).unwrap();
        }
        depth
    }

    fn hierarchy(&self, comp: &[usize], gap: f64, horizontal: bool) -> Vec<(usize, Pt)> {
        let group = self.peer_groups(comp);
        let depths = self.group_depths(comp, &group);
        let depth = |i: usize| depths[i];
        let layers_n = comp.iter().map(|&i| depth(i)).max().unwrap_or(0) + 1;
        let mut layers: Vec<Vec<usize>> = vec![vec![]; layers_n];
        for &i in comp {
            layers[depth(i)].push(i);
        }
        // Extent along the layer, and across it.
        let along = |i: usize| if horizontal { self.nodes[i].h } else { self.nodes[i].w };
        let across = |i: usize| if horizontal { self.nodes[i].w } else { self.nodes[i].h };

        let space = |a: usize, b: usize| {
            let r = self.room(a, b);
            gap.max(if horizontal { r.y } else { r.x })
        };

        let mut vnode: Vec<Option<usize>> = vec![];
        let mut vert = vec![usize::MAX; self.nodes.len()];
        let mut rows: Vec<Vec<usize>> = vec![vec![]; layers_n];
        for (l, layer) in layers.iter().enumerate() {
            for &i in layer {
                vert[i] = vnode.len();
                rows[l].push(vnode.len());
                vnode.push(Some(i));
            }
        }
        let mut up: Vec<Vec<usize>> = vec![vec![]; vnode.len()];
        let mut down: Vec<Vec<usize>> = vec![vec![]; vnode.len()];
        let mut aoff: std::collections::HashMap<(usize, usize), f64> = std::collections::HashMap::new();
        for &i in comp {
            for &j in &self.adj[i] {
                let (a, b) = if depth(i) < depth(j) { (i, j) } else { (j, i) };
                if i > j || depth(a) == depth(b) {
                    continue;
                }
                let mut prev = vert[a];
                for row in rows.iter_mut().take(depth(b)).skip(depth(a) + 1) {
                    let d = vnode.len();
                    if prev == vert[a] {
                        aoff.insert((vert[a], d), self.anchor(a, b));
                    }
                    vnode.push(None);
                    row.push(d);
                    up.push(vec![prev]);
                    down.push(vec![]);
                    down[prev].push(d);
                    prev = d;
                }
                if prev == vert[a] {
                    aoff.insert((vert[a], vert[b]), self.anchor(a, b));
                }
                aoff.insert((vert[b], prev), self.anchor(b, a));
                down[prev].push(vert[b]);
                up[vert[b]].push(prev);
            }
        }
        let nv = vnode.len();
        let dummy: Vec<bool> = vnode.iter().map(|v| v.is_none()).collect();
        let vgroup: Vec<usize> = (0..nv).map(|v| vnode[v].map_or(usize::MAX - v, |i| group[i])).collect();
        let vsize: Vec<f64> = (0..nv).map(|v| vnode[v].map_or(0.0, along)).collect();

        let mut idx = vec![0usize; nv];
        let reindex = |rows: &Vec<Vec<usize>>, idx: &mut Vec<usize>| {
            for row in rows {
                for (k, &v) in row.iter().enumerate() {
                    idx[v] = k;
                }
            }
        };
        reindex(&rows, &mut idx);
        let off = |w: usize, v: usize| aoff.get(&(w, v)).copied().unwrap_or(0.0);
        let pos = |idx: &Vec<usize>, w: usize, v: usize| idx[w] as f64 + (off(w, v) / vsize[w].max(1.0)).clamp(-0.45, 0.45);
        let crossings = |rows: &Vec<Vec<usize>>, idx: &Vec<usize>| {
            let mut c = 0;
            for row in rows {
                let es: Vec<(usize, usize)> = row.iter().flat_map(|&u| down[u].iter().map(move |&w| (u, w))).collect();
                for (k, &(a1, b1)) in es.iter().enumerate() {
                    for &(a2, b2) in &es[k + 1..] {
                        let ta = pos(idx, a1, b1) - pos(idx, a2, b2);
                        let tb = pos(idx, b1, a1) - pos(idx, b2, a2);
                        if ta * tb < -1e-12 {
                            c += 1;
                        }
                    }
                }
            }
            c
        };
        let pair_crossings = |u: usize, v: usize, idx: &Vec<usize>| {
            let mut c = 0;
            for nb in [&up, &down] {
                for &a in &nb[u] {
                    for &b in &nb[v] {
                        if pos(idx, a, u) > pos(idx, b, v) {
                            c += 1;
                        }
                    }
                }
            }
            c
        };

        let mut in_row = vec![1usize; nv];
        let mut best = rows.clone();
        let mut best_c = crossings(&rows, &idx);
        for sweep in 0..24 {
            if best_c == 0 {
                break;
            }
            let downward = sweep % 2 == 0;
            let order: Vec<usize> = if downward { (1..layers_n).collect() } else { (0..layers_n.saturating_sub(1)).rev().collect() };
            for l in order {
                let nb = if downward { &up } else { &down };
                let keys: Vec<f64> = rows[l]
                    .iter()
                    .map(|&v| {
                        let mut ps: Vec<f64> = nb[v].iter().map(|&w| pos(&idx, w, v)).collect();
                        ps.sort_by(f64::total_cmp);
                        match ps.len() {
                            0 => idx[v] as f64,
                            n if n % 2 == 1 => ps[n / 2],
                            n => (ps[n / 2 - 1] + ps[n / 2]) / 2.0,
                        }
                    })
                    .collect();
                let row = rows[l].clone();
                let group_key = |g: usize| {
                    let ks: Vec<f64> = row.iter().zip(&keys).filter(|(v, _)| vgroup[**v] == g).map(|(_, k)| *k).collect();
                    ks.iter().sum::<f64>() / ks.len() as f64
                };
                let gk: Vec<f64> = row.iter().map(|&v| group_key(vgroup[v])).collect();
                let mut order: Vec<usize> = (0..row.len()).collect();
                order.sort_by(|&a, &b| {
                    gk[a]
                        .total_cmp(&gk[b])
                        .then(vgroup[row[a]].cmp(&vgroup[row[b]]))
                        .then(keys[a].total_cmp(&keys[b]))
                        .then(idx[row[a]].cmp(&idx[row[b]]))
                });
                rows[l] = order.into_iter().map(|k| row[k]).collect();
                reindex(&rows, &mut idx);
            }
            for _ in 0..4 {
                let mut swapped = false;
                for row in rows.iter_mut() {
                    for &v in row.iter() {
                        in_row[v] = row.iter().filter(|&&w| vgroup[w] == vgroup[v]).count();
                    }
                    for k in 0..row.len().saturating_sub(1) {
                        let (u, v) = (row[k], row[k + 1]);
                        if vgroup[u] != vgroup[v] && (in_row[u] > 1 || in_row[v] > 1) {
                            continue;
                        }
                        if pair_crossings(v, u, &idx) < pair_crossings(u, v, &idx) {
                            row.swap(k, k + 1);
                            idx[u] = k + 1;
                            idx[v] = k;
                            swapped = true;
                        }
                    }
                }
                if !swapped {
                    break;
                }
            }
            let c = crossings(&rows, &idx);
            if c < best_c {
                best_c = c;
                best = rows.clone();
            }
        }
        let rows = best;
        reindex(&rows, &mut idx);

        let sep = |u: usize, v: usize| {
            (vsize[u] + vsize[v]) / 2.0
                + match (vnode[u], vnode[v]) {
                    (Some(a), Some(b)) => space(a, b),
                    _ => gap / 2.0,
                }
        };
        let mut x = brandes_koepf(&rows, &up, &down, &dummy, &vsize, &sep);
        refine(&rows, &up, &down, &dummy, &mut x, &sep, &off);
        let pos: Vec<f64> = (0..self.nodes.len()).map(|i| if vert[i] == usize::MAX { 0.0 } else { x[vert[i]] }).collect();
        let layers: Vec<Vec<usize>> = rows.iter().map(|r| r.iter().filter_map(|&v| vnode[v]).collect()).collect();

        // Layers one after another, with room between them for the links
        // (and for the labels on the links to the next layer).
        let mut out = vec![];
        let mut offset = 0.0;
        for (l, layer) in layers.iter().enumerate() {
            let thick = layer.iter().map(|&i| across(i)).fold(0.0, f64::max);
            for &i in layer {
                let c = offset + thick / 2.0;
                out.push((i, if horizontal { Pt::new(c, pos[i]) } else { Pt::new(pos[i], c) }));
            }
            // Labels on the links to the next layer sit in the gap: where
            // they would overlap side by side they stack, so the gap holds
            // as many as overlap at once, plus the margin.
            let mut spans: Vec<(f64, f64, f64, f64)> = vec![];
            for &i in layer {
                for &j in self.adj[i].iter().filter(|&&j| depth(j) == l + 1) {
                    let r = self.label(i, j);
                    if r.w <= 0.0 && r.h <= 0.0 {
                        continue;
                    }
                    let (len, thick) = if horizontal { (r.h, r.w) } else { (r.w, r.h) };
                    let mid = (pos[i] + pos[j]) / 2.0;
                    spans.push((mid - len / 2.0, mid + len / 2.0, thick, r.margin));
                }
            }
            let mut labels: f64 = 0.0;
            for &(a0, a1, _, _) in &spans {
                let at_once: Vec<&(f64, f64, f64, f64)> = spans.iter().filter(|s| s.0 <= a1 && a0 <= s.1).collect();
                let stack: f64 = at_once.iter().map(|s| s.2 + 4.0).sum::<f64>() - 4.0;
                let margin = at_once.iter().map(|s| s.3).fold(0.0, f64::max);
                labels = labels.max(stack + 2.0 * margin);
            }
            offset += thick + (1.5 * gap).max(labels);
        }
        out
    }

    /// Rings around the root; every subtree gets a wedge sized by its
    /// number of leaves, so branches stay together.
    fn radial(&self, comp: &[usize], gap: f64) -> Vec<(usize, Pt)> {
        let root = comp[0];
        let (order, info) = self.bfs(root);
        let n = self.nodes.len();
        let mut children = vec![vec![]; n];
        for &i in &order {
            if let Some((_, Some(p))) = info[i] {
                children[p].push(i);
            }
        }
        let mut leaves = vec![1.0; n];
        for &i in order.iter().rev() {
            if !children[i].is_empty() {
                leaves[i] = children[i].iter().map(|c| leaves[*c]).sum();
            }
        }
        // Ring radii: far enough apart, and wide enough for their nodes.
        let max_depth = order.iter().map(|&i| info[i].unwrap().0).max().unwrap_or(0);
        let step = comp.iter().map(|&i| self.diag(i)).fold(0.0, f64::max) + gap;
        let mut radius = vec![0.0; max_depth + 1];
        for d in 1..=max_depth {
            let ring: f64 = order.iter().filter(|&&i| info[i].unwrap().0 == d).map(|&i| self.diag(i) + gap).sum();
            radius[d] = (radius[d - 1] + step).max(ring / TAU);
        }
        let mut wedge = vec![(0.0, TAU); n];
        let mut out = vec![(root, Pt::default())];
        for &i in &order {
            let (mut start, mut span) = wedge[i];
            // Below the root, children stay within the angle where their
            // ring is still outward of this node (else a chain's leaves
            // would wrap back around the hub).
            let d = info[i].unwrap().0;
            if d > 0 && d < max_depth {
                let cap = 2.0 * (radius[d] / radius[d + 1]).clamp(-1.0, 1.0).acos();
                if span > cap {
                    start += (span - cap) / 2.0;
                    span = cap;
                }
            }
            let mut a = start;
            for &c in &children[i] {
                let share = span * leaves[c] / leaves[i];
                wedge[c] = (a, share);
                let angle = a + share / 2.0 - TAU / 4.0;
                let r = radius[info[c].unwrap().0];
                out.push((c, Pt::new(r * angle.cos(), r * angle.sin())));
                a += share;
            }
        }
        out
    }

    /// Every node on one circle, neighbors next to each other.
    fn circle(&self, gap: f64) -> Vec<Pt> {
        let order: Vec<usize> = self.components().concat();
        let n = order.len();
        let mut out = vec![Pt::default(); self.nodes.len()];
        if n == 1 {
            return out;
        }
        let perimeter: f64 = order.iter().map(|&i| self.diag(i) + gap).sum();
        let r = (perimeter / TAU).max(order.iter().map(|&i| self.diag(i)).fold(0.0, f64::max));
        for (k, &i) in order.iter().enumerate() {
            let a = TAU * k as f64 / n as f64 - TAU / 4.0;
            out[i] = Pt::new(r * a.cos(), r * a.sin());
        }
        out
    }

    /// Rows of equal cells, neighbors close together.
    fn grid(&self, gap: f64) -> Vec<Pt> {
        let order: Vec<usize> = self.components().concat();
        let cols = (order.len() as f64).sqrt().ceil().max(1.0) as usize;
        let cw = self.nodes.iter().map(|n| n.w).fold(0.0, f64::max) + gap;
        let ch = self.nodes.iter().map(|n| n.h).fold(0.0, f64::max) + gap;
        let mut out = vec![Pt::default(); self.nodes.len()];
        for (k, &i) in order.iter().enumerate() {
            out[i] = Pt::new((k % cols) as f64 * cw, (k / cols) as f64 * ch);
        }
        out
    }

    /// Fruchterman-Reingold on one component, from the current positions
    /// (so running it again refines), then overlaps pushed apart.
    fn force(&self, comp: &[usize], gap: f64) -> Vec<(usize, Pt)> {
        let n = comp.len();
        let mut p: Vec<Pt> =
            comp.iter().map(|&i| Pt::new(self.nodes[i].pos.x + self.nodes[i].w / 2.0, self.nodes[i].pos.y + self.nodes[i].h / 2.0)).collect();
        // Start from a circle if positions say nothing (all in one spot).
        let spread = p.iter().map(|q| q.dist(p[0])).fold(0.0, f64::max);
        if spread < 1.0 && n > 1 {
            let r = comp.iter().map(|&i| self.diag(i) + gap).sum::<f64>() / TAU;
            for (k, q) in p.iter_mut().enumerate() {
                let a = TAU * k as f64 / n as f64;
                *q = Pt::new(r * a.cos(), r * a.sin());
            }
        }
        // Index within the component, for the edges.
        let local = |i: usize| comp.iter().position(|&c| c == i);
        let k = comp.iter().map(|&i| self.diag(i)).sum::<f64>() / n.max(1) as f64 + gap;
        let mut temp = k * 2.0;
        for _ in 0..300 {
            let mut disp = vec![Pt::default(); n];
            for i in 0..n {
                for j in i + 1..n {
                    let mut d = p[i].sub(p[j]);
                    if d.len() < 0.01 {
                        // Same spot: nudge apart deterministically.
                        d = Pt::new((i as f64 - j as f64) * 0.1, 0.1);
                    }
                    let f = d.norm().scale(k * k / d.len());
                    disp[i] = disp[i].add(f);
                    disp[j] = disp[j].sub(f);
                }
            }
            for i in 0..n {
                for j in self.adj[comp[i]].iter().filter_map(|&j| local(j)) {
                    if j > i {
                        let d = p[i].sub(p[j]);
                        let f = d.norm().scale(d.len() * d.len() / k);
                        disp[i] = disp[i].sub(f);
                        disp[j] = disp[j].add(f);
                    }
                }
            }
            // A little gravity keeps separate groups from drifting off.
            let center = p.iter().fold(Pt::default(), |a, q| a.add(*q)).scale(1.0 / n as f64);
            for i in 0..n {
                let d = disp[i].add(center.sub(p[i]).scale(0.05));
                p[i] = p[i].add(d.norm().scale(d.len().min(temp)));
            }
            temp = (temp * 0.98).max(k * 0.01);
        }
        self.stretch(comp, &mut p);
        self.separate(comp, &mut p, gap / 2.0);
        comp.iter().copied().zip(p).collect()
    }

    /// Tidy up the current arrangement (returns centers, like the others):
    /// devices at nearly one height share a row; a device and its one linked
    /// device in the next row (each other's nearest) line up in a column; a
    /// device fanning out to several that hang on it alone is centered over
    /// (or under) them; overlaps are pushed apart evenly with room for the
    /// labels in between. The whole stays centered where it was, so tidying
    /// again changes nothing.
    fn tidy(&self, gap: f64) -> Vec<Pt> {
        let n = self.nodes.len();
        if n == 0 {
            return vec![];
        }
        let orig: Vec<Pt> = self.nodes.iter().map(|d| Pt::new(d.pos.x + d.w / 2.0, d.pos.y + d.h / 2.0)).collect();
        let mut c = orig.clone();
        let row_tol = self.nodes.iter().map(|d| d.h).sum::<f64>() / n as f64 * 0.75;
        // Rows: nodes whose y is within `row_tol` of their row's mean.
        let mut order: Vec<usize> = (0..n).collect();
        order.sort_by(|&a, &b| c[a].y.total_cmp(&c[b].y));
        let mut rows: Vec<Vec<usize>> = vec![];
        for i in order {
            match rows.last_mut() {
                Some(g) if c[i].y - g.iter().map(|&j| c[j].y).sum::<f64>() / g.len() as f64 <= row_tol => g.push(i),
                _ => rows.push(vec![i]),
            }
        }
        let mut row_of = vec![0; n];
        for (k, g) in rows.iter().enumerate() {
            let y = g.iter().map(|&i| c[i].y).sum::<f64>() / g.len() as f64;
            for &i in g {
                c[i].y = y;
                row_of[i] = k;
            }
        }
        let next = |i: usize, dk: isize| -> Vec<usize> {
            let mut v: Vec<usize> =
                self.adj[i].iter().copied().filter(|&j| row_of[j] as isize == row_of[i] as isize + dk).collect();
            v.sort_unstable();
            v.dedup();
            v
        };
        // Fans: linked to several in the next row that hang on this one alone.
        let fan = |i: usize, dk: isize| -> Option<Vec<usize>> {
            let kids = next(i, dk);
            (kids.len() >= 2 && kids.iter().all(|&j| next(j, -dk) == [i])).then_some(kids)
        };
        let fans: Vec<(usize, Vec<usize>)> =
            (0..n).filter_map(|i| fan(i, 1).or_else(|| fan(i, -1)).map(|kids| (i, kids))).collect();
        let is_fan = |i: usize| fans.iter().any(|(f, _)| *f == i);

        // Columns: pairs in neighboring rows, linked and each other's nearest
        // (fans excepted), without crossing other pairs.
        let mut block: Vec<usize> = (0..n).collect();
        fn root(b: &mut [usize], mut i: usize) -> usize {
            while b[i] != i {
                b[i] = b[b[i]];
                i = b[i];
            }
            i
        }
        let nearest = |i: usize, dk: isize| {
            next(i, dk).into_iter().filter(|&j| !is_fan(j)).min_by(|&a, &b| {
                (c[a].x - c[i].x).abs().total_cmp(&(c[b].x - c[i].x).abs()).then(a.cmp(&b))
            })
        };
        for row in rows.iter().skip(1) {
            let mut pairs: Vec<(usize, usize)> = row
                .iter()
                .filter(|&&v| !is_fan(v))
                .filter_map(|&v| nearest(v, -1).filter(|&u| nearest(u, 1) == Some(v)).map(|u| (u, v)))
                .collect();
            pairs.sort_by(|a, b| (c[a.0].x - c[a.1].x).abs().total_cmp(&(c[b.0].x - c[b.1].x).abs()));
            let mut kept: Vec<(usize, usize)> = vec![];
            for (u, v) in pairs {
                if kept.iter().all(|&(a, b)| (c[a].x < c[u].x) == (c[b].x < c[v].x)) {
                    kept.push((u, v));
                    let (ru, rv) = (root(&mut block, u), root(&mut block, v));
                    block[rv] = ru;
                }
            }
        }
        let block: Vec<usize> = (0..n).map(|i| root(&mut block, i)).collect();
        // A column stands at its members' mean.
        let mut bx: Vec<f64> = vec![0.0; n];
        for (b, x) in bx.iter_mut().enumerate() {
            let m: Vec<usize> = (0..n).filter(|&i| block[i] == b).collect();
            if !m.is_empty() {
                *x = m.iter().map(|&i| orig[i].x).sum::<f64>() / m.len() as f64;
            }
        }

        let min_gap = (gap * 0.5).max(20.0);
        let x_of = |bx: &[f64], i: usize| bx[block[i]];
        for round in 0..4 {
            // Fans centered, the deepest first so nested ones follow.
            if round < 3 {
                let mut fans = fans.clone();
                fans.sort_by_key(|(f, _)| std::cmp::Reverse(row_of[*f]));
                for (f, kids) in &fans {
                    bx[block[*f]] = kids.iter().map(|&j| x_of(&bx, j)).sum::<f64>() / kids.len() as f64;
                }
            }
            // Overlaps in a row: both sides give way evenly.
            for _ in 0..200 {
                let mut moved = false;
                for g in &rows {
                    let mut g = g.clone();
                    g.sort_by(|&a, &b| x_of(&bx, a).total_cmp(&x_of(&bx, b)).then(orig[a].x.total_cmp(&orig[b].x)));
                    for k in 1..g.len() {
                        let (a, b) = (g[k - 1], g[k]);
                        let need = (self.nodes[a].w + self.nodes[b].w) / 2.0 + min_gap.max(self.room(a, b).x);
                        let short = need - (x_of(&bx, b) - x_of(&bx, a));
                        if short > 0.01 {
                            bx[block[a]] -= short / 2.0;
                            bx[block[b]] += short / 2.0;
                            moved = true;
                        }
                    }
                }
                if !moved {
                    break;
                }
            }
        }
        for (i, q) in c.iter_mut().enumerate() {
            q.x = x_of(&bx, i);
        }
        // Whatever is still too close (columns pulling against each other)
        // is pushed apart along its row.
        for g in &rows {
            let mut g = g.clone();
            g.sort_by(|&a, &b| c[a].x.total_cmp(&c[b].x));
            for k in 1..g.len() {
                let (a, b) = (g[k - 1], g[k]);
                let need = c[a].x + (self.nodes[a].w + self.nodes[b].w) / 2.0 + min_gap.max(self.room(a, b).x);
                c[b].x = c[b].x.max(need);
            }
        }
        // Rows apart: each starts below the one above, with room for the
        // labels on the links between them.
        let mut shift = 0.0;
        for k in 0..rows.len() {
            rows[k].iter().for_each(|&i| c[i].y += shift);
            if k + 1 < rows.len() {
                let bottom = rows[k].iter().map(|&i| c[i].y + self.nodes[i].h / 2.0).fold(f64::MIN, f64::max);
                let top = rows[k + 1].iter().map(|&i| c[i].y + shift - self.nodes[i].h / 2.0).fold(f64::MAX, f64::min);
                let labels = rows[k]
                    .iter()
                    .flat_map(|&i| self.adj[i].iter().filter(|&&j| row_of[j] == k + 1).map(move |&j| (i, j)))
                    .map(|(i, j)| self.room(i, j).y)
                    .fold(0.0, f64::max);
                let need = bottom + min_gap.max(labels);
                if top < need {
                    shift += need - top;
                }
            }
        }
        // Where it was: on average, nothing moved.
        let d = orig.iter().zip(&c).fold(Pt::default(), |s, (o, q)| s.add(o.sub(*q))).scale(1.0 / n as f64);
        c.iter_mut().for_each(|q| *q = q.add(d));
        c
    }

    /// Move linked nodes apart along their link until the stretch of line
    /// between their boxes holds the link's label with its margin.
    fn stretch(&self, comp: &[usize], p: &mut [Pt]) {
        if self.rooms.is_empty() {
            return;
        }
        // From the center to where a ray in direction `u` leaves the box.
        let exit = |n: &Node, u: Pt| (n.w / 2.0 / u.x.abs().max(1e-9)).min(n.h / 2.0 / u.y.abs().max(1e-9));
        for _ in 0..50 {
            let mut moved = false;
            for i in 0..comp.len() {
                for j in i + 1..comp.len() {
                    let r = self.room(comp[i], comp[j]);
                    if r.x <= 0.0 && r.y <= 0.0 {
                        continue;
                    }
                    let d = p[j].sub(p[i]);
                    let u = d.norm();
                    let free = d.len() - exit(&self.nodes[comp[i]], u) - exit(&self.nodes[comp[j]], u);
                    // The label box's length along the line.
                    let need = r.x * u.x.abs() + r.y * u.y.abs();
                    if free + 0.5 < need {
                        let push = u.scale((need - free) / 2.0);
                        p[i] = p[i].sub(push);
                        p[j] = p[j].add(push);
                        moved = true;
                    }
                }
            }
            if !moved {
                break;
            }
        }
    }

    /// Push overlapping boxes (with `margin` around them) apart along the
    /// axis that needs the smaller move.
    fn separate(&self, comp: &[usize], p: &mut [Pt], margin: f64) {
        for _ in 0..100 {
            let mut moved = false;
            for i in 0..p.len() {
                for j in i + 1..p.len() {
                    let (a, b) = (&self.nodes[comp[i]], &self.nodes[comp[j]]);
                    let d = p[j].sub(p[i]);
                    let ox = (a.w + b.w) / 2.0 + margin - d.x.abs();
                    let oy = (a.h + b.h) / 2.0 + margin - d.y.abs();
                    if ox <= 0.0 || oy <= 0.0 {
                        continue;
                    }
                    moved = true;
                    let push = if ox < oy {
                        Pt::new(ox / 2.0 * if d.x >= 0.0 { 1.0 } else { -1.0 }, 0.0)
                    } else {
                        Pt::new(0.0, oy / 2.0 * if d.y >= 0.0 { 1.0 } else { -1.0 })
                    };
                    p[i] = p[i].sub(push);
                    p[j] = p[j].add(push);
                }
            }
            if !moved {
                break;
            }
        }
    }
}

fn brandes_koepf(
    rows: &[Vec<usize>],
    up: &[Vec<usize>],
    down: &[Vec<usize>],
    dummy: &[bool],
    size: &[f64],
    sep: &impl Fn(usize, usize) -> f64,
) -> Vec<f64> {
    let n = up.len();
    let mut idx = vec![0usize; n];
    for row in rows {
        for (k, &v) in row.iter().enumerate() {
            idx[v] = k;
        }
    }
    let mut conflicts = std::collections::HashSet::new();
    for l in 1..rows.len() {
        let (prev, layer) = (&rows[l - 1], &rows[l]);
        let (mut k0, mut scan) = (0usize, 0usize);
        for (i, &v) in layer.iter().enumerate() {
            let w = if dummy[v] { up[v].iter().copied().find(|&u| dummy[u]) } else { None };
            let k1 = w.map_or(prev.len(), |w| idx[w]);
            if w.is_some() || i + 1 == layer.len() {
                for &s in &layer[scan..=i] {
                    for &u in &up[s] {
                        let p = idx[u];
                        if (p < k0 || k1 < p) && !(dummy[u] && dummy[s]) {
                            conflicts.insert((u.min(s), u.max(s)));
                        }
                    }
                }
                scan = i + 1;
                k0 = k1;
            }
        }
    }

    let mut all: Vec<Vec<f64>> = vec![];
    for from_top in [true, false] {
        for from_left in [true, false] {
            let mut layering: Vec<Vec<usize>> = if from_top { rows.to_vec() } else { rows.iter().rev().cloned().collect() };
            if !from_left {
                for r in &mut layering {
                    r.reverse();
                }
            }
            let nb = if from_top { up } else { down };
            let mut pos = vec![0usize; n];
            for r in &layering {
                for (k, &v) in r.iter().enumerate() {
                    pos[v] = k;
                }
            }
            let mut root: Vec<usize> = (0..n).collect();
            let mut align: Vec<usize> = (0..n).collect();
            for r in &layering {
                let mut prev: isize = -1;
                for &v in r {
                    let mut ws = nb[v].clone();
                    if ws.is_empty() {
                        continue;
                    }
                    ws.sort_by_key(|&w| pos[w]);
                    let m = (ws.len() - 1) as f64 / 2.0;
                    for &w in &ws[m.floor() as usize..=m.ceil() as usize] {
                        if align[v] == v && prev < pos[w] as isize && !conflicts.contains(&(v.min(w), v.max(w))) {
                            align[w] = v;
                            root[v] = root[w];
                            align[v] = root[v];
                            prev = pos[w] as isize;
                        }
                    }
                }
            }

            let mut preds: Vec<Vec<(usize, f64)>> = vec![vec![]; n];
            let mut succs: Vec<Vec<(usize, f64)>> = vec![vec![]; n];
            for r in &layering {
                for k in 1..r.len() {
                    let (u, v) = (r[k - 1], r[k]);
                    let (a, b, w) = (root[u], root[v], sep(u, v));
                    preds[b].push((a, w));
                    succs[a].push((b, w));
                }
            }
            let blocks: Vec<usize> = (0..n).filter(|&v| root[v] == v).collect();
            let mut indeg = vec![0usize; n];
            for &b in &blocks {
                indeg[b] = preds[b].len();
            }
            let mut queue: VecDeque<usize> = blocks.iter().copied().filter(|&b| indeg[b] == 0).collect();
            let mut topo = vec![];
            while let Some(b) = queue.pop_front() {
                topo.push(b);
                for &(s, _) in &succs[b] {
                    indeg[s] -= 1;
                    if indeg[s] == 0 {
                        queue.push_back(s);
                    }
                }
            }
            let mut xs = vec![0.0; n];
            for &b in &topo {
                xs[b] = preds[b].iter().map(|&(p, w)| xs[p] + w).fold(0.0, f64::max);
            }
            for &b in topo.iter().rev() {
                let min = succs[b].iter().map(|&(s, w)| xs[s] - w).fold(f64::INFINITY, f64::min);
                if min.is_finite() {
                    xs[b] = f64::max(xs[b], min);
                }
            }
            let sign = if from_left { 1.0 } else { -1.0 };
            all.push((0..n).map(|v| sign * xs[root[v]]).collect());
        }
    }

    let extent = |x: &Vec<f64>| {
        let lo = (0..n).map(|v| x[v] - size[v] / 2.0).fold(f64::INFINITY, f64::min);
        let hi = (0..n).map(|v| x[v] + size[v] / 2.0).fold(f64::NEG_INFINITY, f64::max);
        (lo, hi)
    };
    let narrowest = (0..all.len()).min_by(|&a, &b| {
        let (ea, eb) = (extent(&all[a]), extent(&all[b]));
        (ea.1 - ea.0).total_cmp(&(eb.1 - eb.0))
    });
    let Some(narrowest) = narrowest else { return vec![0.0; n] };
    let (lo, hi) = extent(&all[narrowest]);
    for (k, x) in all.iter_mut().enumerate() {
        let (l, h) = extent(x);
        let shift = if k % 2 == 0 { lo - l } else { hi - h };
        for v in x.iter_mut() {
            *v += shift;
        }
    }
    (0..n)
        .map(|v| {
            let mut c: Vec<f64> = all.iter().map(|x| x[v]).collect();
            c.sort_by(f64::total_cmp);
            (c[1] + c[2]) / 2.0
        })
        .collect()
}

type Block = (Vec<(f64, f64)>, f64, usize);

fn refine(
    rows: &[Vec<usize>],
    up: &[Vec<usize>],
    down: &[Vec<usize>],
    dummy: &[bool],
    x: &mut [f64],
    sep: &impl Fn(usize, usize) -> f64,
    off: &impl Fn(usize, usize) -> f64,
) {
    let weight = |u: usize, v: usize| match (dummy[u], dummy[v]) {
        (true, true) => 8.0,
        (false, false) => 1.0,
        _ => 2.0,
    };
    for sweep in 0..16 {
        let order: Vec<usize> = if sweep % 2 == 0 { (0..rows.len()).collect() } else { (0..rows.len()).rev().collect() };
        for l in order {
            let row = &rows[l];
            let mut blocks: Vec<Block> = vec![];
            let mut offset = 0.0;
            let mut offsets = vec![];
            for (k, &v) in row.iter().enumerate() {
                if k > 0 {
                    offset += sep(row[k - 1], v);
                }
                offsets.push(offset);
                let mut targets: Vec<(f64, f64)> =
                    up[v].iter().chain(&down[v]).map(|&w| (x[w] + off(w, v) - off(v, w) - offset, weight(v, w))).collect();
                if targets.is_empty() {
                    targets.push((x[v] - offset, 0.01));
                }
                let mut block = (targets, 0.0, 1);
                block.1 = weighted_median(&mut block.0);
                while let Some(prev) = blocks.last()
                    && prev.1 > block.1
                {
                    let mut prev = blocks.pop().unwrap();
                    prev.0.append(&mut block.0);
                    prev.2 += block.2;
                    prev.1 = weighted_median(&mut prev.0);
                    block = prev;
                }
                blocks.push(block);
            }
            let mut k = 0;
            for (_, y, len) in blocks {
                for _ in 0..len {
                    x[row[k]] = y + offsets[k];
                    k += 1;
                }
            }
        }
    }
}

fn weighted_median(pts: &mut [(f64, f64)]) -> f64 {
    pts.sort_by(|a, b| a.0.total_cmp(&b.0));
    let total: f64 = pts.iter().map(|p| p.1).sum();
    let mut acc = 0.0;
    for (k, p) in pts.iter().enumerate() {
        acc += p.1;
        if (acc - total / 2.0).abs() < 1e-9 && k + 1 < pts.len() {
            return (p.0 + pts[k + 1].0) / 2.0;
        }
        if acc > total / 2.0 {
            return p.0;
        }
    }
    pts.last().map_or(0.0, |p| p.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn boxes(ranks: &[u8]) -> Vec<Node> {
        ranks.iter().map(|&rank| Node { w: 120.0, h: 60.0, pos: Pt::default(), rank, kind: format!("kind{rank}"), layer: 0, cluster: false }).collect()
    }

    fn overlap(a: Pt, b: Pt) -> bool {
        (a.x - b.x).abs() < 120.0 && (a.y - b.y).abs() < 60.0
    }

    fn no_overlaps(p: &[Pt]) {
        for i in 0..p.len() {
            for j in i + 1..p.len() {
                assert!(!overlap(p[i], p[j]), "{i} and {j} overlap: {:?} {:?}", p[i], p[j]);
            }
        }
    }

    /// internet - fw - core switch - three servers, plus a lone box.
    fn network() -> (Vec<Node>, Vec<(usize, usize)>) {
        let nodes = boxes(&[0, 1, 4, 6, 6, 6, 5]);
        (nodes, vec![(3, 2), (1, 0), (2, 1), (2, 4), (5, 2)])
    }

    #[test]
    fn hierarchy_puts_upstream_devices_on_top() {
        let (nodes, edges) = network();
        let p = arrange(Layout::Hierarchy, &nodes, &edges, 60.0);
        no_overlaps(&p);
        assert!(p[0].y < p[1].y && p[1].y < p[2].y && p[2].y < p[3].y);
        assert_eq!(p[3].y, p[4].y);
        assert_eq!(p[4].y, p[5].y);
        // The single chain is straight above the middle server.
        assert!((p[0].x - p[4].x).abs() < 1.0 && (p[2].x - p[4].x).abs() < 1.0, "{p:?}");
        // The lone box sits beside the component, at the top.
        assert!(p[6].x > p.iter().take(6).map(|q| q.x).fold(f64::MIN, f64::max));
        assert_eq!(p[6].y, p[0].y);
        let lr = arrange(Layout::HierarchyLr, &nodes, &edges, 60.0);
        no_overlaps(&lr);
        assert!(lr[0].x < lr[1].x && lr[1].x < lr[2].x && lr[2].x < lr[3].x);
    }

    #[test]
    fn redundant_pairs_share_a_row_with_the_shared_device_centered_below() {
        // internet; fw-a and fw-b (HA link between them) both on it and on
        // one switch; two servers on the switch.
        let mut nodes = boxes(&[0, 1, 1, 4, 6, 6]);
        let edges = vec![(0, 1), (0, 2), (1, 2), (1, 3), (2, 3), (3, 4), (3, 5)];
        let check = |p: &[Pt]| {
            no_overlaps(p);
            assert_eq!(p[1].y, p[2].y, "firewalls side by side: {p:?}");
            assert!((p[1].x - p[2].x).abs() <= 120.0 + 60.0 + 0.01, "next to each other");
            assert!(p[0].y < p[1].y && p[1].y < p[3].y && p[3].y < p[4].y);
            let mid = (p[1].x + p[2].x) / 2.0;
            assert!((p[3].x - mid).abs() < 1.0, "switch centered under the pair: {p:?}");
            assert!((p[0].x - mid).abs() < 1.0, "internet centered above it");
        };
        check(&arrange(Layout::Hierarchy, &nodes, &edges, 60.0));
        // Only one firewall on the internet: the shared switch still makes
        // them peers.
        let edges = vec![(0, 1), (1, 2), (1, 3), (2, 3), (3, 4), (3, 5)];
        let p = arrange(Layout::Hierarchy, &nodes, &edges, 60.0);
        no_overlaps(&p);
        assert_eq!(p[1].y, p[2].y);
        assert!(p[2].y < p[3].y);
        // Left to right: same column.
        let lr = arrange(Layout::HierarchyLr, &nodes, &edges, 60.0);
        assert_eq!(lr[1].x, lr[2].x);
        // Same type in a chain (core switch -> access switch) is not a pair.
        nodes[2].kind = "kind4".into();
        let chain = vec![(0, 1), (1, 3), (3, 2), (2, 4), (2, 5)];
        let p = arrange(Layout::Hierarchy, &nodes, &chain, 60.0);
        assert!(p[3].y < p[2].y, "access switch below core: {p:?}");
    }

    #[test]
    fn switch_tiers_get_their_own_rows() {
        // A firewall on two core switches (linked to each other), each core
        // switch on both access switches.
        let nodes = boxes(&[1, 4, 4, 4, 4]);
        let edges = vec![(0, 1), (0, 2), (1, 2), (1, 3), (1, 4), (2, 3), (2, 4)];
        let p = arrange(Layout::Hierarchy, &nodes, &edges, 60.0);
        no_overlaps(&p);
        assert_eq!(p[1].y, p[2].y, "core pair side by side: {p:?}");
        assert_eq!(p[3].y, p[4].y, "access pair side by side");
        assert!(p[0].y < p[1].y && p[1].y < p[3].y, "access below core: {p:?}");
        // The same without the firewall: the core pair still goes on top.
        let nodes = boxes(&[4, 4, 4, 4]);
        let edges = vec![(0, 1), (0, 2), (0, 3), (1, 2), (1, 3)];
        let p = arrange(Layout::Hierarchy, &nodes, &edges, 60.0);
        assert_eq!(p[0].y, p[1].y);
        assert_eq!(p[2].y, p[3].y);
        assert!(p[0].y < p[2].y, "{p:?}");
    }

    #[test]
    fn later_layers_go_below_earlier_ones() {
        // Four switches in a ring: on one layer they could share a row; the
        // two on the second layer go below the two on the first.
        let mut nodes = boxes(&[4, 4, 4, 4]);
        nodes[2].layer = 1;
        nodes[3].layer = 1;
        let edges = vec![(0, 2), (0, 3), (1, 2), (1, 3)];
        let p = arrange(Layout::Hierarchy, &nodes, &edges, 60.0);
        no_overlaps(&p);
        assert_eq!(p[0].y, p[1].y);
        assert_eq!(p[2].y, p[3].y);
        assert!(p[0].y < p[2].y, "{p:?}");
        // Even when the second layer holds the most upstream device.
        let mut nodes = boxes(&[4, 0]);
        nodes[1].layer = 1;
        let p = arrange(Layout::Hierarchy, &nodes, &[(0, 1)], 60.0);
        assert!(p[0].y < p[1].y, "{p:?}");
    }

    #[test]
    fn a_link_past_other_rows_runs_straight() {
        let mut nodes = boxes(&[1, 4, 4, 6, 6, 6]);
        nodes[1].kind = "a".into();
        nodes[2].kind = "b".into();
        nodes[5].layer = 1;
        let edges = vec![(0, 1), (0, 2), (1, 3), (1, 4), (2, 5)];
        let p = arrange(Layout::Hierarchy, &nodes, &edges, 60.0);
        no_overlaps(&p);
        assert!(p[5].y > p[3].y, "{p:?}");
        assert!((p[5].x - p[2].x).abs() < 1.0, "straight down: {p:?}");
        assert!((p[0].x - (p[1].x + p[2].x) / 2.0).abs() < 1.0, "centered over its two: {p:?}");
    }

    #[test]
    fn devices_on_a_redundant_pair_sit_centered_under_it() {
        let mut nodes = boxes(&[4, 4, 6, 6, 6]);
        nodes[0].w = 480.0;
        nodes[1].w = 480.0;
        nodes[2].w = 60.0;
        nodes[3].w = 60.0;
        nodes[4].w = 60.0;
        let edges = vec![(0, 1), (0, 2), (0, 3), (0, 4), (1, 2), (1, 3), (1, 4)];
        let label = LabelRoom { w: 70.0, h: 16.0, margin: 6.0 };
        let rooms = vec![LabelRoom::default(), label, label, label, label, label, label];
        let p = arrange_with_labels(Layout::Hierarchy, &nodes, &edges, &rooms, 60.0);
        let center = |i: usize| p[i].x + nodes[i].w / 2.0;
        let pair = (center(0) + center(1)) / 2.0;
        assert!((center(3) - pair).abs() < 1.0, "{p:?}");
        assert!((center(2) + center(4) - 2.0 * pair).abs() < 1.0, "symmetric: {p:?}");
    }

    #[test]
    fn locations_sit_side_by_side_headed_by_their_entry() {
        let mut nodes = boxes(&[1, 4, 3, 4, 6]);
        nodes[2].kind = "lb".into();
        for (i, layer) in [(1, 1), (2, 1), (3, 2), (4, 2)] {
            nodes[i].layer = layer;
            nodes[i].cluster = true;
        }
        let edges = vec![(0, 1), (0, 3), (1, 2), (3, 4), (1, 3)];
        for kind in [Layout::Hierarchy, Layout::HierarchyLr] {
            let p = arrange(kind, &nodes, &edges, 60.0);
            no_overlaps(&p);
            let lr = kind == Layout::HierarchyLr;
            let down = |q: Pt| if lr { q.x } else { q.y };
            let side = |q: Pt| if lr { q.y } else { q.x };
            assert_eq!(down(p[1]), down(p[3]), "both entries on one row: {p:?}");
            assert!(down(p[0]) < down(p[1]) && down(p[1]) < down(p[2]), "the entry heads its location: {p:?}");
            let size = if lr { 60.0 } else { 120.0 };
            let span = |a: usize, b: usize| (side(p[a]).min(side(p[b])), side(p[a]).max(side(p[b])) + size);
            let (l1, l2) = (span(1, 2), span(3, 4));
            assert!(l1.1 + 60.0 <= l2.0 || l2.1 + 60.0 <= l1.0, "locations apart: {l1:?} {l2:?}");
        }
    }

    #[test]
    fn lines_into_locations_do_not_cross() {
        let ranks = [0, 0, 2, 2, 4, 4, 2, 4, 4, 6, 6, 4, 6, 6];
        let mut nodes = boxes(&ranks);
        let kinds = ["internet", "internet", "router", "router", "switch", "switch", "router", "switch", "switch", "client", "server", "switch", "client", "server"];
        let layers = [1, 1, 2, 2, 2, 2, 3, 3, 3, 3, 3, 4, 4, 4];
        for i in 0..nodes.len() {
            nodes[i].kind = kinds[i].into();
            nodes[i].layer = layers[i];
            nodes[i].cluster = true;
        }
        let (sw, sw2, switch, sw3) = (4, 5, 7, 11);
        let edges = vec![
            (0, 2), (1, 3), (2, 3), (2, sw), (2, sw2), (3, sw), (3, sw2),
            (sw, sw3), (sw2, switch), (6, switch), (switch, 8), (8, 9), (8, 10), (sw3, 12), (sw3, 13),
        ];
        let p = arrange(Layout::Hierarchy, &nodes, &edges, 60.0);
        no_overlaps(&p);
        assert_eq!(p[sw].x < p[sw2].x, p[sw3].x < p[switch].x, "{p:?}");
    }

    #[test]
    fn labels_get_room_with_their_margin() {
        // Router on top of a switch, a labeled link between them, and a
        // second switch beside the first one, linked to it with a label.
        let nodes = boxes(&[2, 4, 6]);
        let edges = vec![(0, 1), (1, 2)];
        let plain = arrange(Layout::Hierarchy, &nodes, &edges, 40.0);
        // 17 high label + 2 x 50 margin between the rows; 200 wide (with
        // margins) between the switch and the server.
        let rooms = vec![LabelRoom { w: 30.0, h: 17.0, margin: 50.0 }, LabelRoom { w: 150.0, h: 0.0, margin: 25.0 }];
        let p = arrange_with_labels(Layout::Hierarchy, &nodes, &edges, &rooms, 40.0);
        assert!(p[1].y - (p[0].y + 60.0) >= 117.0 - 0.01, "rows apart: {p:?}");
        assert!(p[1].y - p[0].y > plain[1].y - plain[0].y);
        // Left to right, the width counts.
        let lr = arrange_with_labels(Layout::HierarchyLr, &nodes, &edges, &rooms, 40.0);
        assert!(lr[2].x - (lr[1].x + 120.0) >= 200.0 - 0.01, "{lr:?}");
        // Force-directed: the free line between linked boxes holds the label.
        let f = arrange_with_labels(Layout::Force, &nodes, &edges, &rooms, 40.0);
        let c = |i: usize| Pt::new(f[i].x + 60.0, f[i].y + 30.0);
        let u = c(2).sub(c(1)).norm();
        let exit = (60.0 / u.x.abs().max(1e-9)).min(30.0 / u.y.abs().max(1e-9));
        let free = c(1).dist(c(2)) - 2.0 * exit;
        assert!(free + 1.0 >= 200.0 * u.x.abs() + 50.0 * u.y.abs(), "free {free}: {f:?}");
    }

    #[test]
    fn tidy_straightens_without_moving_much() {
        // A router roughly above two switches, and a server roughly under
        // each switch; all a little off.
        let mut nodes = boxes(&[2, 4, 4, 6, 6, 6]);
        let at = [(205.0, 12.0), (52.0, 160.0), (371.0, 148.0), (47.0, 309.0), (379.0, 296.0), (402.0, 300.0)];
        for (n, (x, y)) in nodes.iter_mut().zip(at) {
            n.pos = Pt::new(x, y);
        }
        let edges = vec![(0, 1), (0, 2), (1, 3), (2, 4), (2, 5)];
        let p = arrange(Layout::Tidy, &nodes, &edges, 60.0);
        no_overlaps(&p);
        // Rows and columns line up.
        assert_eq!(p[1].y, p[2].y);
        assert!(p[3].y == p[4].y && p[4].y == p[5].y);
        assert_eq!(p[1].x, p[3].x, "server under its switch");
        // The router is centered over its two switches.
        assert!(((p[0].x + 60.0) - (p[1].x + p[2].x + 120.0) / 2.0).abs() < 1e-9, "{p:?}");
        // Nothing went far, except the two servers that sat on each other.
        for i in 0..4 {
            assert!(p[i].dist(nodes[i].pos) < 60.0, "{i} moved from {:?} to {:?}", nodes[i].pos, p[i]);
        }
        assert!(p[5].x >= p[4].x + 120.0 + 30.0, "pushed off its neighbor: {p:?}");
        assert!((p[2].x - (p[4].x + p[5].x) / 2.0).abs() < 1e-9, "switch centered over its servers: {p:?}");
        // Tidy again: nothing moves.
        let mut again = nodes.clone();
        again.iter_mut().zip(&p).for_each(|(n, q)| n.pos = *q);
        let q = arrange(Layout::Tidy, &again, &edges, 60.0);
        assert!(p.iter().zip(&q).all(|(a, b)| a.dist(*b) < 1e-6), "{p:?}\n{q:?}");
    }

    #[test]
    fn tidy_lines_up_redundant_pairs_and_stays_put() {
        // internet over two routers, each over a firewall over a switch;
        // both switches linked to both servers (crosswise). Switches are
        // off to the right of their firewalls, as drawn by hand.
        let mut nodes = boxes(&[0, 2, 2, 3, 3, 4, 4, 6, 6]);
        let at = [(140.0, 0.0), (40.0, 200.0), (265.0, 200.0), (40.0, 380.0), (265.0, 380.0), (145.0, 540.0), (370.0, 540.0), (145.0, 780.0), (370.0, 780.0)];
        for (n, (x, y)) in nodes.iter_mut().zip(at) {
            n.pos = Pt::new(x, y);
        }
        let edges = vec![(0, 1), (0, 2), (1, 2), (1, 3), (2, 4), (3, 4), (3, 5), (4, 6), (5, 7), (5, 8), (6, 7), (6, 8)];
        let mut p = arrange(Layout::Tidy, &nodes, &edges, 60.0);
        no_overlaps(&p);
        // Each side is one straight column; the internet over the middle.
        for (a, b) in [(1, 3), (3, 5), (5, 7), (2, 4), (4, 6), (6, 8)] {
            assert!((p[a].x - p[b].x).abs() < 1e-9, "{a} over {b}: {p:?}");
        }
        assert!((p[0].x - (p[1].x + p[2].x) / 2.0).abs() < 1e-9, "{p:?}");
        // Tidying again and again neither moves nor spreads anything.
        for _ in 0..5 {
            let mut again = nodes.clone();
            again.iter_mut().zip(&p).for_each(|(n, q)| n.pos = *q);
            let q = arrange(Layout::Tidy, &again, &edges, 60.0);
            assert!(p.iter().zip(&q).all(|(a, b)| a.dist(*b) < 1e-6), "{p:?}\n{q:?}");
            p = q;
        }
        for i in 0..nodes.len() {
            assert!(p[i].dist(nodes[i].pos) < 80.0, "{i} moved from {:?} to {:?}", nodes[i].pos, p[i]);
        }
    }

    #[test]
    fn hierarchy_untangles_crossings() {
        // Two parents whose children were listed crosswise.
        let nodes = boxes(&[0, 2, 2, 6, 6, 6, 6]);
        let edges = vec![(0, 1), (0, 2), (1, 5), (1, 6), (2, 3), (2, 4)];
        let p = arrange(Layout::Hierarchy, &nodes, &edges, 40.0);
        let left_parent = if p[1].x < p[2].x { 1 } else { 2 };
        let kids: [usize; 2] = if left_parent == 1 { [5, 6] } else { [3, 4] };
        let others: [usize; 2] = if left_parent == 1 { [3, 4] } else { [5, 6] };
        assert!(kids.iter().all(|&k| others.iter().all(|&o| p[k].x < p[o].x)), "{p:?}");
    }

    #[test]
    fn radial_circle_grid_and_force_do_not_overlap() {
        let (nodes, edges) = network();
        for kind in [Layout::Radial, Layout::Circle, Layout::Grid, Layout::Force] {
            let p = arrange(kind, &nodes, &edges, 40.0);
            assert_eq!(p.len(), nodes.len());
            assert!(p.iter().all(|q| q.x.is_finite() && q.y.is_finite()), "{kind:?}");
            no_overlaps(&p);
        }
        // Radial: the internet box is the hub, the switch's servers are on
        // the outermost ring, all equally far out.
        let p = arrange(Layout::Radial, &nodes, &edges, 40.0);
        let c = |i: usize| Pt::new(p[i].x + 60.0, p[i].y + 30.0);
        let r = |i: usize| c(i).dist(c(0));
        assert!(r(1) < r(2) && r(2) < r(3));
        assert!((r(3) - r(4)).abs() < 0.01 && (r(4) - r(5)).abs() < 0.01);
        // A chain keeps heading outward: the servers hang beyond the switch,
        // not wrapped back level with the hub.
        assert!((3..6).all(|i| c(i).y > c(2).y), "{p:?}");
        // Force-directed: the lone box is packed beside the rest, not
        // pushed far away.
        let f = arrange(Layout::Force, &nodes, &edges, 40.0);
        let right = (0..6).map(|i| f[i].x + 120.0).fold(f64::MIN, f64::max);
        assert!((f[6].x - right - 80.0).abs() < 0.01, "{f:?}");
        // Grid: 7 boxes make 3 columns.
        let g = arrange(Layout::Grid, &nodes, &edges, 40.0);
        let mut xs: Vec<i64> = g.iter().map(|q| q.x as i64).collect();
        xs.sort();
        xs.dedup();
        assert_eq!(xs.len(), 3);
    }

    #[test]
    fn force_keeps_linked_devices_closer_than_unlinked() {
        let mut nodes = boxes(&[5; 6]);
        for (i, n) in nodes.iter_mut().enumerate() {
            n.pos = Pt::new((i % 3) as f64 * 400.0, (i / 3) as f64 * 400.0);
        }
        // Two triangles.
        let edges = vec![(0, 1), (1, 2), (2, 0), (3, 4), (4, 5), (5, 3)];
        let p = arrange(Layout::Force, &nodes, &edges, 40.0);
        no_overlaps(&p);
        let d = |a: usize, b: usize| p[a].dist(p[b]);
        let inside = [d(0, 1), d(1, 2), d(3, 4), d(4, 5)].into_iter().fold(0.0, f64::max);
        let across = [d(0, 3), d(1, 4), d(2, 5)].into_iter().fold(f64::MAX, f64::min);
        assert!(inside < across, "inside {inside} across {across}");
        // Same input, same output.
        assert_eq!(p, arrange(Layout::Force, &nodes, &edges, 40.0));
    }
}
