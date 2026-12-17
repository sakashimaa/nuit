use std::{
    collections::HashSet,
    fs, io,
    path::{Path, PathBuf},
};

use gpui_kit::SharedString;

use crate::document::Document;

pub(super) enum Kind {
    Folder { path: PathBuf, expanded: bool },
    File(Document),
}

pub(super) struct Row {
    pub kind: Kind,
    pub name: SharedString,
    pub depth: usize,
}

pub(super) fn read_children(path: &Path, depth: usize) -> io::Result<Vec<Row>> {
    let mut rows = Vec::new();
    for entry in fs::read_dir(path)? {
        let entry = entry?;
        let ty = entry.file_type()?;
        let kind = if ty.is_dir() {
            Kind::Folder {
                path: entry.path(),
                expanded: false,
            }
        } else if ty.is_file() {
            Kind::File(Document::File(entry.path()))
        } else {
            continue;
        };

        rows.push(Row {
            name: entry.file_name().to_string_lossy().into_owned().into(),
            depth,
            kind,
        });
    }

    rows.sort_by_cached_key(|row| (matches!(row.kind, Kind::File(_)), row.name.to_lowercase()));
    Ok(rows)
}

pub(super) struct Tree {
    pub folder: SharedString,
    pub selected: usize,
    rows: Vec<Row>,
    drafts: Vec<Row>,
}

impl Tree {
    pub fn read(root: &Path, active: &Document) -> io::Result<Self> {
        let mut tree = Self {
            folder: root
                .file_name()
                .unwrap_or(root.as_os_str())
                .to_string_lossy()
                .into_owned()
                .into(),
            selected: 0,
            rows: read_children(root, 0)?,
            drafts: Vec::new(),
        };

        /* Reveal only the active file's ancestors when reopening the panel. */
        if let Document::File(path) = active
            && let Some(parent) = path.parent()
            && let Ok(relative) = parent.strip_prefix(root)
        {
            let mut dir = root.to_path_buf();
            for (depth, part) in relative.iter().enumerate() {
                dir.push(part);
                let Some(index) = tree.folder_index(&dir) else {
                    break;
                };
                let Ok(children) = read_children(&dir, depth + 1) else {
                    break;
                };

                tree.expand(index, children);
            }
        }

        Ok(tree)
    }

    pub fn len(&self) -> usize {
        self.rows.len() + self.drafts.len()
    }

    pub fn row(&self, index: usize) -> Option<&Row> {
        self.rows
            .get(index)
            .or_else(|| self.drafts.get(index - self.rows.len()))
    }

    pub fn select_file(&mut self, document: &Document) {
        if let Some(index) = self
            .rows
            .iter()
            .chain(&self.drafts)
            .position(|row| matches!(&row.kind, Kind::File(file) if file == document))
        {
            self.selected = index;
        }
    }

    pub fn folder_index(&self, path: &Path) -> Option<usize> {
        self.rows
            .iter()
            .position(|row| matches!(&row.kind, Kind::Folder { path: dir, .. } if dir == path))
    }

    pub fn expand(&mut self, index: usize, children: Vec<Row>) {
        let Kind::Folder { expanded, .. } = &mut self.rows[index].kind else {
            return;
        };
        *expanded = true;
        if self.selected > index {
            self.selected += children.len();
        }

        self.rows.splice(index + 1..index + 1, children);
    }

    pub fn collapse_selected(&mut self) {
        let row = &mut self.rows[self.selected];
        let Kind::Folder { expanded, .. } = &mut row.kind else {
            return;
        };
        *expanded = false;
        let depth = row.depth;

        let start = self.selected + 1;
        let count = self.rows[start..]
            .iter()
            .take_while(|row| row.depth > depth)
            .count();
        self.rows.drain(start..start + count);
    }

    /* A collapsed subtree already owns its drafts. Only show a separate row
    for scratch buffers and files that cannot be reached through the tree. */
    pub fn include_drafts(&mut self, dirty: &HashSet<Document>) {
        self.drafts.clear();
        for file in dirty {
            let Document::File(path) = file else { continue };
            if self.rows.iter().any(|row| match &row.kind {
                Kind::File(listed) => listed == file,
                Kind::Folder {
                    path: dir,
                    expanded,
                } => !expanded && path.starts_with(dir),
            }) {
                continue;
            }

            self.drafts.push(Row {
                kind: Kind::File(file.clone()),
                name: path.to_string_lossy().into_owned().into(),
                depth: 0,
            });
        }

        self.drafts.sort_by(|a, b| a.name.cmp(&b.name));
        if dirty.contains(&Document::Scratch) {
            self.drafts.push(Row {
                kind: Kind::File(Document::Scratch),
                name: "scratch.ts  ·  In memory".into(),
                depth: 0,
            });
        }

        self.selected = self.selected.min(self.len().saturating_sub(1));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn project() -> tempfile::TempDir {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        fs::create_dir_all(root.join("src/lib")).unwrap();
        fs::create_dir(root.join("assets")).unwrap();

        for file in ["README.md", "a.ts", "src/main.ts", "src/lib/a.ts"] {
            fs::write(root.join(file), "text").unwrap();
        }

        dir
    }

    fn visible(tree: &Tree) -> Vec<(&str, usize)> {
        (0..tree.len())
            .map(|index| {
                let row = tree.row(index).unwrap();
                (row.name.as_str(), row.depth)
            })
            .collect()
    }

    #[test]
    fn directories_come_first_and_children_are_loaded_on_demand() {
        let dir = project();
        let root = dir.path();
        let mut tree = Tree::read(root, &Document::Scratch).unwrap();
        assert_eq!(
            visible(&tree),
            [("assets", 0), ("src", 0), ("a.ts", 0), ("README.md", 0)]
        );

        tree.selected = 2;
        tree.expand(1, read_children(&root.join("src"), 1).unwrap());
        assert_eq!(&visible(&tree)[2..4], &[("lib", 1), ("main.ts", 1)]);
        assert_eq!(tree.selected, 4);
        assert_eq!(tree.row(tree.selected).unwrap().name.as_str(), "a.ts");
    }

    #[test]
    fn reveals_the_active_file_and_collapses_only_descendants() {
        let dir = project();
        let root = dir.path();
        let active = Document::File(root.join("src/lib/a.ts"));
        let mut tree = Tree::read(root, &active).unwrap();
        tree.select_file(&active);
        assert_eq!(tree.selected, 3);
        assert_eq!(visible(&tree)[3], ("a.ts", 2));
        assert!(matches!(
            tree.rows[0].kind,
            Kind::Folder {
                expanded: false,
                ..
            }
        ));

        tree.selected = 1;
        tree.collapse_selected();
        assert_eq!(
            visible(&tree),
            [("assets", 0), ("src", 0), ("a.ts", 0), ("README.md", 0)]
        );
        assert_eq!(tree.selected, 1);
        assert!(matches!(
            tree.rows[1].kind,
            Kind::Folder {
                expanded: false,
                ..
            }
        ));
    }

    #[test]
    fn empty_folders_toggle_and_reopening_reads_new_files() {
        let dir = project();
        let assets = dir.path().join("assets");
        let mut tree = Tree::read(dir.path(), &Document::Scratch).unwrap();
        tree.expand(0, read_children(&assets, 1).unwrap());
        assert!(matches!(
            tree.rows[0].kind,
            Kind::Folder { expanded: true, .. }
        ));
        assert_eq!(tree.len(), 4);

        tree.collapse_selected();
        fs::write(assets.join("new.ts"), "").unwrap();
        tree.expand(0, read_children(&assets, 1).unwrap());
        assert_eq!(visible(&tree)[1], ("new.ts", 1));
    }

    #[test]
    fn collapsed_drafts_are_hidden_without_losing_external_or_scratch_buffers() {
        let dir = project();
        let root = dir.path();
        let nested = Document::File(root.join("src/main.ts"));
        let dirty = HashSet::from([
            nested,
            Document::File(root.join("a.ts")),
            Document::File(root.join("missing.ts")),
            Document::Scratch,
        ]);
        let mut tree = Tree::read(root, &Document::Scratch).unwrap();
        tree.include_drafts(&dirty);
        assert_eq!(tree.len(), 6);

        tree.expand(1, read_children(&root.join("src"), 1).unwrap());
        tree.include_drafts(&dirty);
        assert_eq!(tree.len(), 8);
        tree.select_file(&Document::Scratch);
        assert_eq!(tree.selected, 7);

        tree.include_drafts(&HashSet::new());
        assert_eq!(tree.len(), 6);
        assert_eq!(tree.selected, 5);
    }
}
