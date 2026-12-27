pub mod console;
pub mod inspector;
pub mod modal;
pub mod modules;
pub mod plugins;
pub mod topbar;
pub mod warnings;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MainTab {
    Modules,
    Plugins,
    GitGraph,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum InspectorTab {
    #[default]
    ModuleGit,
    Warnings,
    RepoOps,
}
