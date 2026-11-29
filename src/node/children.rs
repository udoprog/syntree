use core::fmt;
use core::iter::FusedIterator;

use crate::flavor::Flavor;
use crate::links::TokenLinks;
use crate::node::{Element, Id, Node, NodeOrToken, SkipTokens, Token};
use crate::pointer::Pointer;
use crate::tree::Tree;

/// An iterator over the children of a node or the root of a tree, nodes and
/// tokens in order.
///
/// The children of a level are its tokens merged in source order with its
/// chain of interior nodes, so both directions step in constant time.
///
/// Note that this iterator also implements [Default], allowing it to
/// effectively create an empty iterator in case a particular sibling is not
/// available:
///
/// ```
/// let mut tree = syntree::tree! {
///     "root" => {
///         "child1" => {
///             "child2" => {
///                 "token1"
///             }
///         },
///         "child3" => {}
///     }
/// };
///
/// let mut it = tree.first().and_then(|n| n.last()).map(|n| n.children()).unwrap_or_default();
/// assert_eq!(it.next().map(|n| n.value()), None);
/// # Ok::<_, Box<dyn core::error::Error>>(())
/// ```
///
/// See [`Tree::children`][crate::Tree::children] or [`Node::children`][crate::Node::children].
///
/// # Examples
///
/// ```
/// let mut tree = syntree::tree! {
///     "root" => {
///         "child1" => {
///             "child2" => {}
///         },
///         "child3" => {}
///     },
///     "root2" => {
///         "child4" => {}
///     }
/// };
///
/// assert_eq!(
///     tree.children().map(|n| n.value()).collect::<Vec<_>>(),
///     ["root", "root2"]
/// );
///
/// assert_eq!(
///     tree.children().rev().map(|n| n.value()).collect::<Vec<_>>(),
///     ["root2", "root"]
/// );
///
/// let root = tree.first().ok_or("missing root node")?;
///
/// assert_eq!(
///     root.children().map(|n| n.value()).collect::<Vec<_>>(),
///     ["child1", "child3"]
/// );
///
/// assert_eq!(
///     root.children().rev().map(|n| n.value()).collect::<Vec<_>>(),
///     ["child3", "child1"]
/// );
/// # Ok::<_, Box<dyn core::error::Error>>(())
/// ```
pub struct Children<'a, T, F>
where
    T: Copy,
    F: Flavor,
{
    tree: Option<&'a Tree<T, F>>,
    /// The node whose children are iterated, `None` at the root.
    parent: Option<F::Pointer>,
    /// The token position and next interior node at the front.
    front: (usize, Option<F::Pointer>),
    /// The token position and previous interior node at the back.
    back: (usize, Option<F::Pointer>),
    /// The last element yielded from the front.
    front_last: Option<Id<F::Pointer>>,
    /// The last element yielded from the back.
    back_last: Option<Id<F::Pointer>>,
    done: bool,
    /// Whether trivia tokens are yielded.
    trivia: bool,
}

impl<'a, T, F> Children<'a, T, F>
where
    T: Copy,
    F: Flavor,
{
    #[inline]
    pub(crate) fn new(
        tree: &'a Tree<T, F>,
        parent: Option<F::Pointer>,
        front: (usize, Option<F::Pointer>),
        back: (usize, Option<F::Pointer>),
    ) -> Self {
        Self {
            tree: Some(tree),
            parent,
            front,
            back,
            front_last: None,
            back_last: None,
            done: false,
            trivia: false,
        }
    }

    /// Include trivia tokens, which this iterator skips by default.
    ///
    /// See [`Builder::trivia`][crate::Builder::trivia].
    ///
    /// # Examples
    ///
    /// ```
    /// let mut tree = syntree::Builder::new();
    /// tree.token("a", 1)?;
    /// tree.trivia("ws", 1)?;
    /// tree.token("b", 1)?;
    /// let tree = tree.build()?;
    ///
    /// let values = tree.children().map(|e| e.value()).collect::<Vec<_>>();
    /// assert_eq!(values, ["a", "b"]);
    ///
    /// let values = tree.children().with_trivia().map(|e| e.value()).collect::<Vec<_>>();
    /// assert_eq!(values, ["a", "ws", "b"]);
    ///
    /// let values = tree.children().with_trivia().rev().map(|e| e.value()).collect::<Vec<_>>();
    /// assert_eq!(values, ["b", "ws", "a"]);
    /// # Ok::<_, Box<dyn core::error::Error>>(())
    /// ```
    #[must_use]
    pub const fn with_trivia(mut self) -> Self {
        self.trivia = true;
        self
    }

    /// Construct a [`SkipTokens`] iterator from the remainder of this iterator.
    /// This filters out tokens and yields only interior [`Node`]s.
    ///
    /// See [`SkipTokens`] for documentation.
    #[must_use]
    pub const fn skip_tokens(self) -> SkipTokens<Self> {
        SkipTokens::new(self)
    }

    /// Get the next interior node from the iterator, advancing past tokens.
    ///
    /// # Examples
    ///
    /// ```
    /// let tree = syntree::tree! {
    ///     ("token1", 1),
    ///     "child1" => {
    ///         "token2"
    ///     },
    ///     ("token3", 1),
    ///     "child2" => {
    ///         "token4"
    ///     },
    ///     ("token5", 1),
    ///     "child3" => {
    ///         "token6"
    ///     },
    ///     ("token7", 1)
    /// };
    ///
    /// let mut it = tree.children();
    /// let mut out = Vec::new();
    ///
    /// while let Some(n) = it.next_node() {
    ///     out.push(n.value());
    /// }
    ///
    /// assert_eq!(out, ["child1", "child2", "child3"]);
    ///
    /// let mut it = tree.children();
    ///
    /// let c1 = it.next_node().ok_or("missing child1")?;
    /// let c2 = it.next_node().ok_or("missing child2")?;
    /// let c3 = it.next_node().ok_or("missing child3")?;
    ///
    /// assert_eq!([c1.value(), c2.value(), c3.value()], ["child1", "child2", "child3"]);
    /// # Ok::<_, Box<dyn core::error::Error>>(())
    /// ```
    #[inline]
    pub fn next_node(&mut self) -> Option<Node<'a, T, F>> {
        self.find_map(NodeOrToken::into_node)
    }

    /// Peek the next element from the front.
    fn peek_front(&self) -> Option<Id<F::Pointer>> {
        if self.done {
            return None;
        }

        let id = self
            .tree?
            .next_at(self.parent, self.front.0, self.front.1)?;

        if Some(id) == self.back_last {
            return None;
        }

        Some(id)
    }

    /// Peek the next element from the back.
    fn peek_back(&self) -> Option<Id<F::Pointer>> {
        if self.done {
            return None;
        }

        let id = self.tree?.prev_at(self.parent, self.back.0, self.back.1)?;

        if Some(id) == self.front_last {
            return None;
        }

        Some(id)
    }
}

/// The outcome of a single step of [`Children`].
enum Step<'a, T, F>
where
    T: Copy,
    F: Flavor,
{
    /// An element to yield.
    Yield(Element<'a, T, F>),
    /// A trivia token was stepped over.
    Skip,
    /// The iterator is exhausted.
    End,
}

impl<'a, T, F> Children<'a, T, F>
where
    T: Copy,
    F: Flavor,
{
    /// Step from the front.
    ///
    /// This is [`Tree::next_at`], [`Tree::after`], the trivia test and the
    /// element lookup fused, so each step looks its entry up once.
    #[inline]
    fn step_front(&mut self, tree: &'a Tree<T, F>) -> Step<'a, T, F> {
        let (tok, node) = self.front;

        if let Some(id) = node {
            let Some(links) = tree.node_links(id) else {
                return Step::End;
            };

            if links.tok_start.get() <= tok {
                let next = Id::Node(id);

                if Some(next) == self.back_last {
                    return Step::End;
                }

                self.front = (links.tok_end.get(), links.next);
                self.front_last = Some(next);
                return Step::Yield(NodeOrToken::Node(Node::from_links(tree, links, id)));
            }
        }

        let tokens = tree.tokens();
        let mut index = tok;

        let Some(mut links) = tokens.get(index) else {
            return Step::End;
        };

        // A gap entry is always directly followed by its token.
        if links.is_gap() {
            let Some((n, l)) = index.checked_add(1).and_then(|n| Some((n, tokens.get(n)?))) else {
                return Step::End;
            };

            index = n;
            links = l;
        }

        if links.parent() != self.parent {
            return Step::End;
        }

        let (Some(id), Some(after)) = (F::Pointer::new(index), index.checked_add(1)) else {
            return Step::End;
        };

        let next = Id::Token(id);

        if Some(next) == self.back_last {
            return Step::End;
        }

        self.front = (after, node);
        self.front_last = Some(next);

        if !self.trivia && links.is_trivia() {
            return Step::Skip;
        }

        Step::Yield(NodeOrToken::Token(Token::from_links(tree, links, id)))
    }

    /// Step from the back, the mirror of [`Children::step_front`] fusing
    /// [`Tree::prev_at`] with the position before the element.
    #[inline]
    fn step_back(&mut self, tree: &'a Tree<T, F>) -> Step<'a, T, F> {
        let (mut tok, node) = self.back;
        let tokens = tree.tokens();

        // A position right after a gap entry is the same as the one before it,
        // since nothing is ever placed between a gap and its token.
        if let Some(index) = tok.checked_sub(1) {
            if tokens.get(index).is_some_and(TokenLinks::is_gap) {
                tok = index;
            }
        }

        if let Some(id) = node {
            let Some(links) = tree.node_links(id) else {
                return Step::End;
            };

            if links.tok_end.get() >= tok {
                let prev = Id::Node(id);

                if Some(prev) == self.front_last {
                    return Step::End;
                }

                self.back = (links.tok_start.get(), links.prev);
                self.back_last = Some(prev);
                return Step::Yield(NodeOrToken::Node(Node::from_links(tree, links, id)));
            }
        }

        let Some(index) = tok.checked_sub(1) else {
            return Step::End;
        };

        let Some(links) = tokens.get(index) else {
            return Step::End;
        };

        if links.is_gap() || links.parent() != self.parent {
            return Step::End;
        }

        let Some(id) = F::Pointer::new(index) else {
            return Step::End;
        };

        let prev = Id::Token(id);

        if Some(prev) == self.front_last {
            return Step::End;
        }

        self.back = (index, node);
        self.back_last = Some(prev);

        if !self.trivia && links.is_trivia() {
            return Step::Skip;
        }

        Step::Yield(NodeOrToken::Token(Token::from_links(tree, links, id)))
    }
}

impl<'a, T, F> Iterator for Children<'a, T, F>
where
    T: Copy,
    F: Flavor,
{
    type Item = Element<'a, T, F>;

    #[inline]
    fn next(&mut self) -> Option<Self::Item> {
        let tree = self.tree?;

        while !self.done {
            match self.step_front(tree) {
                Step::Yield(element) => return Some(element),
                Step::Skip => {}
                Step::End => self.done = true,
            }
        }

        None
    }

    #[inline]
    fn size_hint(&self) -> (usize, Option<usize>) {
        if self.done {
            return (0, Some(0));
        }

        let len = self.tree.map_or(0, Tree::len);
        (usize::from(self.peek_front().is_some()), Some(len))
    }
}

impl<T, F> DoubleEndedIterator for Children<'_, T, F>
where
    T: Copy,
    F: Flavor,
{
    #[inline]
    fn next_back(&mut self) -> Option<Self::Item> {
        let tree = self.tree?;

        while !self.done {
            match self.step_back(tree) {
                Step::Yield(element) => return Some(element),
                Step::Skip => {}
                Step::End => self.done = true,
            }
        }

        None
    }
}

impl<T, F> FusedIterator for Children<'_, T, F>
where
    T: Copy,
    F: Flavor,
{
}

impl<T, F> Clone for Children<'_, T, F>
where
    T: Copy,
    F: Flavor,
{
    #[inline]
    fn clone(&self) -> Self {
        Self {
            tree: self.tree,
            parent: self.parent,
            front: self.front,
            back: self.back,
            front_last: self.front_last,
            back_last: self.back_last,
            done: self.done,
            trivia: self.trivia,
        }
    }
}

impl<T, F> Default for Children<'_, T, F>
where
    T: Copy,
    F: Flavor,
{
    #[inline]
    fn default() -> Self {
        Self {
            tree: None,
            parent: None,
            front: (0, None),
            back: (0, None),
            front_last: None,
            back_last: None,
            done: true,
            trivia: false,
        }
    }
}

impl<T, F> fmt::Debug for Children<'_, T, F>
where
    T: Copy + fmt::Debug,
    F: Flavor<Index: fmt::Debug>,
{
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let element = |id| self.tree.and_then(|tree| tree.element(id));

        f.debug_struct("Children")
            .field("first", &self.peek_front().and_then(element))
            .field("last", &self.peek_back().and_then(element))
            .finish()
    }
}
