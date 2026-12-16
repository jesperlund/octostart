use crate::Category;

/// What launching an entry does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// An installed app.
    App,
    /// A page of the Windows Settings app; the id is its `ms-settings:` URI.
    Setting,
}

/// One launchable entry from the platform's app index.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct App {
    /// Stable identity, used for launch history and icon lookup. On Windows
    /// this is the item's parsing name in the AppsFolder (an AppUserModelID or
    /// a known-folder-relative path).
    pub id: String,
    /// Display name, matched against the query and highlighted.
    pub name: String,
    /// Secondary line (target file, "Store app", ...).
    pub detail: String,
    pub category: Category,
    /// Extra search terms that are matched but not shown, such as `cmd` for
    /// Command Prompt or an executable's file name.
    pub keywords: Vec<String>,
    pub kind: Kind,
}

impl App {
    pub fn new(id: impl Into<String>, name: impl Into<String>, detail: impl Into<String>) -> Self {
        let name = name.into();
        let id = id.into();
        let category = crate::categorize(&name, &id);
        let keywords = crate::category::aliases(&name)
            .iter()
            .map(|alias| alias.to_string())
            .collect();
        Self {
            id,
            name,
            detail: detail.into(),
            category,
            keywords,
            kind: Kind::App,
        }
    }

    pub fn with_keyword(mut self, keyword: impl Into<String>) -> Self {
        let keyword = keyword.into();
        if !keyword.is_empty()
            && !keyword.eq_ignore_ascii_case(&self.name)
            && !self.keywords.contains(&keyword)
        {
            self.keywords.push(keyword);
        }
        self
    }
}
