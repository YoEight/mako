use bytes::Bytes;
use sha2::{Digest, Sha256};
use std::collections::VecDeque;
use std::fs::OpenOptions;
use std::io::{BufReader, Read};
use std::marker::PhantomData;
use std::path::{Path, PathBuf};
use std::ptr::NonNull;
use std::{fs, io};

pub struct Attributes {
    pub name: String,
    pub directory: bool,
    pub size: usize,
    pub sha: Bytes,
}

#[derive(Copy, Clone)]
pub struct Settings {
    pub sha: bool,
}

#[allow(dead_code)]
pub struct TreeNode {
    setts: Settings,
    root: Option<Node>,
}

impl TreeNode {
    pub fn new(setts: Settings, root: Node) -> Self {
        Self {
            setts,
            root: Some(root),
        }
    }

    pub fn from_file_path(setts: Settings, path: &str) -> io::Result<Self> {
        struct Item {
            node: NonNull<Node>,
            visited: bool,
        }

        let meta = fs::metadata(path)?;
        let mut buffer = if setts.sha {
            Vec::with_capacity(4_196)
        } else {
            Vec::new()
        };

        let attrs = Attributes {
            name: path.to_string(),
            directory: meta.is_dir(),
            size: meta.len() as usize,
            sha: Bytes::new(),
        };

        if meta.is_file() {
            return Ok(TreeNode::new(setts, Node::new(attrs)));
        }

        let mut stack = Vec::new();
        let mut root = Node::new(attrs);

        stack.push(Item {
            node: NonNull::from(&mut root),
            visited: false,
        });

        while let Some(mut item) = stack.pop() {
            let node = unsafe { item.node.as_mut() };
            let path = node.path();

            if item.visited {
                // for stable processing, we make sure that children are always sorted in the same
                // order.
                node.children
                    .sort_by(|a, b| unsafe { a.as_ref().attrs.name.cmp(&b.as_ref().attrs.name) });

                if setts.sha {
                    node.attrs.sha = generate_directory_sha(node);
                }

                continue;
            }

            item.visited = true;
            stack.push(item);

            if node.is_directory() {
                for entry in fs::read_dir(&path)?.flatten() {
                    let meta = entry.metadata()?;
                    let directory = meta.is_dir();
                    let size: usize;
                    let sha: Bytes;

                    if meta.is_dir() {
                        size = 0;
                        sha = Bytes::new();
                    } else {
                        size = meta.len() as usize;

                        if setts.sha {
                            sha = generate_file_sha(&mut buffer, entry.path())?
                        } else {
                            sha = Bytes::new();
                        }
                    }

                    let child = node.add_child(Node::new(Attributes {
                        name: entry.file_name().to_string_lossy().to_string(),
                        directory,
                        size,
                        sha,
                    }));

                    if meta.is_dir() {
                        stack.push(Item {
                            node: child,
                            visited: false,
                        });
                    }
                }
            }
        }

        Ok(TreeNode::new(setts, root))
    }

    pub fn size(&self) -> usize {
        if let Some(n) = &self.root {
            n.size()
        } else {
            0
        }
    }

    pub fn path(&self) -> PathBuf {
        if let Some(n) = &self.root {
            n.path()
        } else {
            PathBuf::new()
        }
    }

    pub fn bfs(&mut self) -> BfsMut<'_> {
        let mut fifo = VecDeque::new();

        if let Some(n) = &mut self.root {
            fifo.push_back(NonNull::from(n));
        }

        BfsMut { _root: self, fifo }
    }

    pub fn dfs(&self) -> Dfs<'_> {
        let mut stack = Vec::new();

        if let Some(n) = &self.root {
            stack.push(Item::new(NonNull::from(n)));
        }

        Dfs {
            _inner: PhantomData,
            stack,
        }
    }
}

pub struct BfsMut<'a> {
    _root: &'a mut TreeNode,
    fifo: VecDeque<NonNull<Node>>,
}

impl<'a> Iterator for BfsMut<'a> {
    type Item = &'a mut Node;

    fn next(&mut self) -> Option<Self::Item> {
        let mut node_ref = self.fifo.pop_front()?;
        let node = unsafe { node_ref.as_mut() };

        for child in node.children.iter().copied() {
            self.fifo.push_back(child);
        }

        Some(node)
    }
}

struct Item<A> {
    node: A,
    visited: bool,
}

impl<A> Item<A> {
    fn new(node: A) -> Self {
        Self {
            node,
            visited: false,
        }
    }
}

pub struct Dfs<'a> {
    _inner: PhantomData<&'a TreeNode>,
    stack: Vec<Item<NonNull<Node>>>,
}

impl<'a> Iterator for Dfs<'a> {
    type Item = &'a Node;

    fn next(&mut self) -> Option<Self::Item> {
        loop {
            let mut item = self.stack.pop()?;
            let current = unsafe { item.node.as_ref() };

            if item.visited || current.is_file() {
                return Some(current);
            }

            item.visited = true;
            self.stack.push(item);

            for child in current.children.iter().rev() {
                self.stack.push(Item::new(*child));
            }
        }
    }
}

pub struct Node {
    pub attrs: Attributes,
    pub parent: Option<NonNull<Node>>,
    pub children: Vec<NonNull<Node>>,
}

impl Node {
    pub fn new(attrs: Attributes) -> Self {
        Self {
            attrs,
            parent: None,
            children: vec![],
        }
    }

    pub fn is_directory(&self) -> bool {
        self.attrs.directory
    }

    pub fn is_file(&self) -> bool {
        !self.is_directory()
    }

    pub fn add_child(&mut self, mut child: Self) -> NonNull<Self> {
        child.parent = Some(NonNull::from(&mut *self));
        let node_ref = unsafe { NonNull::new_unchecked(Box::into_raw(Box::new(child))) };

        self.children.push(node_ref);
        node_ref
    }

    pub fn path(&self) -> PathBuf {
        let mut path = PathBuf::from(&self.attrs.name);

        for node in self.parents() {
            path = Path::new(&node.attrs.name).join(path);
        }

        path
    }

    pub fn size(&self) -> usize {
        let mut size = self.attrs.size;

        for node in self.parents() {
            size += node.size();
        }

        size
    }

    pub fn parents(&self) -> Parents<'_> {
        Parents {
            _inner: PhantomData,
            parent: self.parent,
        }
    }
}

pub struct Parents<'a> {
    _inner: PhantomData<&'a Node>,
    parent: Option<NonNull<Node>>,
}

impl<'a> Iterator for Parents<'a> {
    type Item = &'a Node;

    fn next(&mut self) -> Option<Self::Item> {
        let current = self.parent.take()?;
        let current = unsafe { current.as_ref() };

        self.parent = current.parent;

        Some(current)
    }
}

fn generate_file_sha<P: AsRef<Path>>(buffer: &mut Vec<u8>, filepath: P) -> io::Result<Bytes> {
    let file = OpenOptions::new()
        .create(false)
        .write(false)
        .read(true)
        .open(filepath)?;

    let mut reader = BufReader::with_capacity(8_192, file);
    let mut hasher = Sha256::new();

    loop {
        let read = reader.read(buffer.as_mut())?;
        if read == 0 {
            break;
        }

        hasher.update(&buffer[..read]);
    }

    Ok(Bytes::from(hasher.finalize().to_vec()))
}

fn generate_directory_sha(node: &Node) -> Bytes {
    let mut hasher = Sha256::new();

    for child in &node.children {
        unsafe { hasher.update(child.as_ref().attrs.sha.as_ref()) };
    }

    Bytes::from(hasher.finalize().to_vec())
}
