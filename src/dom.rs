//! Arbre du document : un simple tableau de nœuds reliés par index.

pub type NodeId = usize;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Ns {
    Html,
    Svg,
    MathMl,
    Other,
}

#[derive(Clone, Debug)]
pub struct Elem {
    pub name: String,
    pub ns: Ns,
    pub attrs: Vec<(String, String)>,
}

impl Elem {
    pub fn attr(&self, n: &str) -> Option<&str> {
        self.attrs.iter().find(|a| a.0 == n).map(|a| a.1.as_str())
    }
}

#[derive(Clone, Debug)]
pub enum Kind {
    Document,
    Element(Elem),
    Text(String),
    Comment,
    ProcessingInstruction(String),
    /// Racine d'un arbre d'ombre déclaratif, attachée à son hôte par `Dom::shadow`.
    ShadowRoot,
}

#[derive(Clone, Debug)]
pub struct Node {
    pub parent: Option<NodeId>,
    pub children: Vec<NodeId>,
    pub kind: Kind,
}

#[derive(Default, Debug)]
pub struct Dom {
    pub nodes: Vec<Node>,
    pub quirks: bool,
    pub limited_quirks: bool,
    pub xml: bool,
    pub shadow: std::collections::HashMap<NodeId, NodeId>,
}

impl Dom {
    pub fn new() -> Dom {
        let mut d = Dom::default();
        d.push(Kind::Document);
        d
    }
    pub fn push(&mut self, kind: Kind) -> NodeId {
        self.nodes.push(Node { parent: None, children: vec![], kind });
        self.nodes.len() - 1
    }
    pub fn append(&mut self, parent: NodeId, child: NodeId) {
        self.detach(child);
        self.nodes[child].parent = Some(parent);
        self.nodes[parent].children.push(child);
    }
    pub fn insert_before(&mut self, parent: NodeId, child: NodeId, before: NodeId) {
        self.detach(child);
        let i = self.nodes[parent].children.iter().position(|&c| c == before).unwrap_or(self.nodes[parent].children.len());
        self.nodes[child].parent = Some(parent);
        self.nodes[parent].children.insert(i, child);
    }
    pub fn detach(&mut self, child: NodeId) {
        if let Some(p) = self.nodes[child].parent.take() {
            self.nodes[p].children.retain(|&c| c != child);
        }
    }
    pub fn elem(&self, n: NodeId) -> Option<&Elem> {
        match &self.nodes[n].kind {
            Kind::Element(e) => Some(e),
            _ => None,
        }
    }
    pub fn name(&self, n: NodeId) -> &str {
        self.elem(n).map(|e| e.name.as_str()).unwrap_or("")
    }
    pub fn is_html(&self, n: NodeId, name: &str) -> bool {
        self.elem(n).is_some_and(|e| e.ns == Ns::Html && e.name == name)
    }
    pub fn attr(&self, n: NodeId, a: &str) -> Option<&str> {
        self.elem(n).and_then(|e| e.attr(a))
    }
    pub fn parent(&self, n: NodeId) -> Option<NodeId> {
        self.nodes[n].parent
    }
    /// Élément parent ; un arbre d'ombre remonte à son hôte.
    pub fn parent_elem(&self, n: NodeId) -> Option<NodeId> {
        self.nodes[n].parent.filter(|&p| matches!(self.nodes[p].kind, Kind::Element(_)))
    }
    pub fn text_of(&self, n: NodeId) -> String {
        let mut s = String::new();
        self.collect_text(n, &mut s);
        s
    }
    fn collect_text(&self, n: NodeId, s: &mut String) {
        if let Kind::Text(t) = &self.nodes[n].kind {
            s.push_str(t)
        }
        for &c in &self.nodes[n].children {
            self.collect_text(c, s)
        }
    }
    pub fn root(&self) -> Option<NodeId> {
        self.nodes[0].children.iter().copied().find(|&c| self.elem(c).is_some())
    }
    pub fn walk(&self, n: NodeId, f: &mut dyn FnMut(NodeId)) {
        f(n);
        for &c in &self.nodes[n].children {
            self.walk(c, f)
        }
        if let Some(&s) = self.shadow.get(&n) {
            self.walk(s, f)
        }
    }
    /// Comme `walk`, sans entrer dans les arbres d'ombre.
    pub fn walk_tree(&self, n: NodeId, f: &mut dyn FnMut(NodeId)) {
        f(n);
        for &c in &self.nodes[n].children {
            self.walk_tree(c, f)
        }
    }
    pub fn by_id(&self, id: &str) -> Option<NodeId> {
        (0..self.nodes.len()).find(|&n| self.attr(n, "id") == Some(id))
    }
}
